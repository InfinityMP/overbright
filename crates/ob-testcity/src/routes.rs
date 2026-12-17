//! The city's roads and routes (issue #92, slice 2): the files of `TRACKS/ROUTESL4RA/` a race reads, written in the
//! original's byte layouts from numbers in this source.
//!
//! One circuit, track number [`TRACK`], drives once round the ring road of [`crate::world`] counter-clockwise: a rounded
//! square of straights joined by quarter circles of [`CORNER`] metres. The same centreline gives
//!
//! * `Paths4001.bin`: the container `0x80034147` with the road network (`0x34148` nodes, `0x34149` four segments, one per
//!   side and the corner after it), one route trigger (`0x3414A`, a reset zone on the start straight) and the track's
//!   checkpoint list (`0x3414C`, a loop);
//! * `Routes4001F.bin`: the AI route file (`0x34121` one race record with a control point every few metres and its
//!   lane speeds, `0x34122` the one junction that closes the loop);
//! * `TrackPosMarkersAll.bin`: the markers (`0x34146`): eight grid slots, the start and finish line and the three split
//!   boundaries.
//!
//! Nothing is read from a file; every number is below. The names are hashed with the engine's own name hash.

use crate::chunks::{Out, put_f32, put_u16, put_u32};
use crate::world::RING;
use ob_formats::formats::hash::bin_hash;

/// The track's number; the region is the engine's `L4RA` (an `L4RA` track of 40xx), the circuit is ours.
pub const TRACK: u16 = 4001;
/// The radius of the corners, m. The corner arc stays on the ring road (half width 8 m) for 20 m.
pub const CORNER: f32 = 20.0;
/// Half the road's width, m.
pub const HALF_WIDTH: f32 = 8.0;
/// Where the straights end: the centreline's corner is at `RING`, the arc starts `CORNER` before it.
const STRAIGHT_END: f32 = RING - CORNER;
/// Control points per straight and per corner.
const PER_STRAIGHT: usize = 28;
const PER_CORNER: usize = 6;
/// Points per quarter of the circuit (a straight and the corner after it); a quarter is one road segment.
pub const PER_QUARTER: usize = PER_STRAIGHT + PER_CORNER;
/// The start line's point index on the first straight.
pub const START_POINT: usize = 8;
/// The grid slots behind the start line.
pub const GRID_SLOTS: usize = 8;

/// One point of the centreline.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub at: [f32; 2],
    /// The unit direction of travel.
    pub dir: [f32; 2],
    /// The distance from the first point along the circuit, m.
    pub coord: f32,
    /// The distance to the next point (the first after the last), m.
    pub next: f32,
}

/// The circuit's centreline, counter-clockwise from the start of the south straight: 136 points.
pub fn centreline() -> Vec<Point> {
    let step = 2.0 * STRAIGHT_END / PER_STRAIGHT as f32;
    let mut raw: Vec<([f32; 2], [f32; 2])> = Vec::new();
    // Quarter q starts with the straight whose direction is (1,0) turned q quarters, then the corner.
    for q in 0..4 {
        let (c, s) = [(1.0f32, 0.0f32), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)][q];
        // The left normal; the side line the straight runs on is RING away from the centre, on the other side.
        let (px, py) = (-s, c);
        let (ox, oy) = (-px * RING, -py * RING);
        for k in 0..PER_STRAIGHT {
            let along = -STRAIGHT_END + step * k as f32;
            raw.push(([ox + c * along, oy + s * along], [c, s]));
        }
        // The corner: centre STRAIGHT_END ahead on the straight's line, CORNER to the left.
        let centre = [ox + c * STRAIGHT_END + px * CORNER, oy + s * STRAIGHT_END + py * CORNER];
        for j in 0..PER_CORNER {
            let a = (q as f32 * 90.0 - 90.0 + 15.0 * j as f32).to_radians();
            raw.push(([centre[0] + CORNER * a.cos(), centre[1] + CORNER * a.sin()], [-a.sin(), a.cos()]));
        }
    }
    let n = raw.len();
    let mut out = Vec::with_capacity(n);
    let mut coord = 0.0f32;
    for i in 0..n {
        let (a, b) = (raw[i].0, raw[(i + 1) % n].0);
        let next = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        out.push(Point { at: a, dir: raw[i].1, coord, next });
        coord += next;
    }
    out
}

/// The circuit's centreline the other way round (clockwise): the same points in reverse order, each facing the other
/// way, with the distances measured along the new direction. The backward route file (`Routes4001B.bin`) holds these.
pub fn centreline_backward() -> Vec<Point> {
    let fwd = centreline();
    let raw: Vec<Point> = fwd.iter().rev().map(|p| Point { dir: [-p.dir[0], -p.dir[1]], ..*p }).collect();
    let n = raw.len();
    let mut coord = 0.0f32;
    (0..n)
        .map(|i| {
            let (a, b) = (raw[i].at, raw[(i + 1) % n].at);
            let next = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
            let p = Point { coord, next, ..raw[i] };
            coord += next;
            p
        })
        .collect()
}

/// The circuit's length, m.
pub fn length() -> f32 {
    centreline().iter().map(|p| p.next).sum()
}

fn le16(v: i16) -> [u8; 2] {
    v.to_le_bytes()
}

// ---- Routes4001F.bin ---------------------------------------------------------------------------------------------

const ROUTE_RECORD: usize = 0x8C;
const ROUTE_POINT: usize = 0x38;
/// The record's id; control points name it in their flags.
pub const RECORD_ID: u16 = 1;
/// A control point's flags: the record id, bit 11 (a start point for racers), bit 27 (for a human racer) and the
/// traffic intersection bits 19 to 24 all set (none).
const POINT_FLAGS: u32 = RECORD_ID as u32 | 0x800 | 0x0800_0000 | 0x01F8_0000;
/// The extra flag bits of free roam's points: the traffic fill may place a car here (bits 25 and 26).
const TRAFFIC_BITS: u32 = 0x0600_0000;

fn route_record(points: &[Point]) -> Vec<u8> {
    let mut r = vec![0u8; ROUTE_RECORD];
    put_u32(&mut r, 0, 11);
    put_u32(&mut r, 4, 11);
    put_u16(&mut r, 8, 1);
    put_u16(&mut r, 0x0A, RECORD_ID);
    put_u32(&mut r, 0x0C, 0); // kind 0: a race record
    r[0x10..0x10 + 14].copy_from_slice(b"TrackRoutesTC1");
    put_f32(&mut r, 0x30, 1.0);
    r[0x34..0x36].copy_from_slice(&le16(points.len() as i16));
    r[0x36..0x38].copy_from_slice(&le16(points.len() as i16));
    put_f32(&mut r, 0x38, points[0].coord);
    put_f32(&mut r, 0x3C, points[points.len() - 1].coord);
    r[0x44..0x46].copy_from_slice(&le16(TRACK as i16));
    for k in 1..4 {
        r[0x44 + k * 2..0x46 + k * 2].copy_from_slice(&le16(-1));
    }
    for k in 0..4 {
        r[0x4C + k * 2..0x4E + k * 2].copy_from_slice(&le16(-1));
    }
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(p.at[k]);
            hi[k] = hi[k].max(p.at[k]);
        }
    }
    for (k, v) in [lo[0], lo[1], hi[0], hi[1]].into_iter().enumerate() {
        put_f32(&mut r, 0x60 + k * 4, v);
    }
    put_u32(&mut r, 0x70, 0x40); // bit 6: listed
    put_f32(&mut r, 0x78, 999.0);
    put_f32(&mut r, 0x80, 999.0);
    r[0x82..0x8C].fill(1); // lanes 0 to 9 exist
    r
}

fn route_point(p: &Point, junction: Option<u16>, traffic: bool) -> Vec<u8> {
    let mut b = vec![0u8; ROUTE_POINT];
    put_f32(&mut b, 0, p.at[0]);
    put_f32(&mut b, 4, p.at[1]);
    put_f32(&mut b, 8, p.coord);
    put_u32(&mut b, 0x0C, POINT_FLAGS | if traffic { TRAFFIC_BITS } else { 0 });
    put_u16(&mut b, 0x10, (p.next * 256.0).round() as u16); // 1/256 m
    // z (+0x12, i16 in 1/8 m) is 0: the floor is flat.
    let hw = (HALF_WIDTH * 256.0) as u16;
    put_u16(&mut b, 0x14, hw);
    put_u16(&mut b, 0x16, hw);
    b[0x18..0x1A].copy_from_slice(&le16((p.dir[0] * 32767.0).round() as i16));
    b[0x1A..0x1C].copy_from_slice(&le16((p.dir[1] * 32767.0).round() as i16));
    put_u16(&mut b, 0x1C, junction.unwrap_or(0xFFFF));
    put_u16(&mut b, 0x1E, 0xFFFF);
    // Lane positions (1/128 of the half width): the two racing lines in the middle, traffic lanes 2 to 5 on the right
    // side forward, 6 to 9 on the left.
    let lanes: [i8; 10] = [0, 0, 24, 48, 72, 88, -24, -48, -72, -88];
    for (k, v) in lanes.into_iter().enumerate() {
        b[0x22 + k] = v as u8;
    }
    // Lane speeds, m/s: the racing lines read 100 on disk (the engine computes the corners' own limits when the race
    // loads, `ob_world::setup::racing_speeds`), traffic 20.
    let speeds: [u8; 10] = [100, 100, 20, 20, 20, 20, 20, 20, 20, 20];
    b[0x2C..0x36].copy_from_slice(&speeds);
    b
}

/// `Routes4001F.bin`: the records chunk, then the junction chunk (the 4 zero bytes and one race link, type 2, from the
/// last point to the first).
pub fn routes_file() -> Vec<u8> {
    routes_file_of(&centreline(), false)
}

/// `RoutesFreeRoam.bin`: the same road with its points open to the traffic fill.
pub fn routes_file_free_roam() -> Vec<u8> {
    routes_file_of(&centreline(), true)
}

/// `Routes4001B.bin`: the same road travelled the other way.
pub fn routes_file_backward() -> Vec<u8> {
    routes_file_of(&centreline_backward(), false)
}

fn routes_file_of(points: &[Point], traffic: bool) -> Vec<u8> {
    let mut body = route_record(points);
    let last = points.len() - 1;
    for (i, p) in points.iter().enumerate() {
        body.extend(route_point(p, (i == last).then_some(0), traffic));
    }
    let mut o = Out::default();
    o.leaf(0x34121, &body);
    let mut j = vec![0u8; 4 + 32];
    // target point [0] and [1], target record [0] and [1]
    put_u16(&mut j, 4 + 4, 0);
    put_u16(&mut j, 4 + 6, 0);
    put_u16(&mut j, 4 + 8, RECORD_ID);
    put_u16(&mut j, 4 + 10, RECORD_ID);
    put_u32(&mut j, 4 + 0x0C, 2); // type 2: a race link; bit 18 clear: for travel with the points
    put_u32(&mut j, 4 + 0x10, u32::MAX); // -1
    o.leaf(0x34122, &j);
    o.buf
}

// ---- Paths4001.bin -----------------------------------------------------------------------------------------------

const ROAD_NODE: usize = 0x18;
const ROAD_SEGMENT: usize = 0xDC;

/// The road network's chunks: a node per control point, four segments.
fn road_chunks(points: &[Point]) -> (Vec<u8>, Vec<u8>) {
    let n = points.len();
    let mut nodes = Vec::with_capacity(n * ROAD_NODE);
    for (i, p) in points.iter().enumerate() {
        let mut b = vec![0u8; ROAD_NODE];
        put_f32(&mut b, 0, p.at[0]);
        put_f32(&mut b, 4, p.at[1]);
        put_u16(&mut b, 8, (i / PER_QUARTER) as u16);
        b[0x0A] = 20; // keeps the node for a locator within 10 m
        b[0x0B] = 20;
        b[0x0C..0x0E].copy_from_slice(&le16(((i + n - 1) % n) as i16));
        b[0x0E..0x10].copy_from_slice(&le16(((i + 1) % n) as i16));
        b[0x10..0x12].copy_from_slice(&le16(-1));
        put_f32(&mut b, 0x14, p.coord);
        nodes.extend(b);
    }
    let mut segs = Vec::with_capacity(4 * ROAD_SEGMENT);
    for q in 0..4usize {
        let mut s = vec![0u8; ROAD_SEGMENT];
        let name = format!("TC_Ring{q}");
        s[..name.len()].copy_from_slice(name.as_bytes());
        let (first, end) = (q * PER_QUARTER, (q + 1) * PER_QUARTER);
        put_u16(&mut s, 0x1C, first as u16);
        put_u16(&mut s, 0x1E, end as u16);
        s[0x22] = 1; // one exit at the first end: back to the quarter before, entered from its last end (direction 1)
        s[0x23] = 1; // one exit at the last end: on to the quarter after (direction 0)
        put_u16(&mut s, 0x24, ((q + 3) % 4) as u16);
        s[0x26] = 1;
        put_u16(&mut s, 0x44, ((q + 1) % 4) as u16);
        s[0x46] = 0;
        let length: f32 = points[first..end].iter().map(|p| p.next).sum();
        put_f32(&mut s, 0x64, length);
        put_f32(&mut s, 0x6C, length);
        segs.extend(s);
    }
    (nodes, segs)
}

/// The checkpoint list of the track: one checkpoint on each quarter and the first again, so the list closes the loop.
pub fn checkpoints() -> Vec<[f32; 2]> {
    let pts = centreline();
    let mut v: Vec<[f32; 2]> = (0..4).map(|q| pts[q * PER_QUARTER + 17].at).collect();
    v.push(v[0]);
    v
}

fn checkpoint_chunk() -> Vec<u8> {
    let cps = checkpoints();
    let mut r = vec![0u8; 0x110];
    put_u16(&mut r, 0, TRACK);
    r[2] = cps.len() as u8;
    r[3] = 1; // loops
    r[5] = (2.0 * HALF_WIDTH) as u8; // width, m
    for (i, c) in cps.iter().enumerate() {
        put_f32(&mut r, 8 + i * 8, c[0]);
        put_f32(&mut r, 12 + i * 8, c[1]);
    }
    r
}

/// One reset zone (trigger kind 4) over the start straight: a human reset in it puts the car back at its position
/// facing +x.
fn trigger_chunk() -> Vec<u8> {
    let mut t = vec![0u8; 0x44];
    put_u32(&mut t, 0, 4);
    let start = centreline()[START_POINT].at;
    put_f32(&mut t, 4, start[0]);
    put_f32(&mut t, 8, start[1]);
    put_f32(&mut t, 0x0C, 1.0);
    put_f32(&mut t, 0x10, 0.0);
    for (k, v) in
        [start[0] - 40.0, start[1] - HALF_WIDTH, start[0] + 40.0, start[1] + HALF_WIDTH].into_iter().enumerate()
    {
        put_f32(&mut t, 0x20 + k * 4, v);
    }
    put_u32(&mut t, 0x30, bin_hash("TC_RESET_START"));
    put_u16(&mut t, 0x40, 0);
    put_u16(&mut t, 0x42, 0x44);
    t
}

/// `Paths4001.bin`.
pub fn paths_file() -> Vec<u8> {
    let (nodes, segs) = road_chunks(&centreline());
    let mut o = Out::default();
    let c = o.begin(0x8003_4147);
    o.leaf(0x34148, &nodes);
    o.leaf(0x34149, &segs);
    o.leaf(0x3414A, &trigger_chunk());
    o.leaf(0x3414C, &checkpoint_chunk());
    o.end(c);
    o.buf
}

// ---- TrackPosMarkersAll.bin --------------------------------------------------------------------------------------

/// One marker's record (0x30 bytes).
fn marker(name: &str, slot: u32, at: [f32; 3], heading_bam16: u16) -> Vec<u8> {
    let mut r = vec![0u8; 0x30];
    put_u32(&mut r, 0, 11);
    put_u32(&mut r, 4, 11);
    put_u32(&mut r, 8, bin_hash(name));
    put_u32(&mut r, 0x0C, slot);
    put_f32(&mut r, 0x10, at[0]);
    put_f32(&mut r, 0x14, at[1]);
    put_f32(&mut r, 0x18, at[2]);
    put_u16(&mut r, 0x20, heading_bam16);
    put_u16(&mut r, 0x24, TRACK);
    r
}

/// The grid slot `k`'s position, behind the start line: two cars a row, rows 8 m apart, the pole slot nearest the line.
/// Backward the cars face -x and the grid lies on the other side of the line (+x), the road's right-hand side mirrored.
pub fn grid_slot_in(k: usize, backward: bool) -> [f32; 2] {
    let line = centreline()[START_POINT].at;
    let row = (k / 2) as f32;
    let side = if k % 2 == 0 { -2.5 } else { 2.5 };
    if backward { [line[0] + 8.0 + 8.0 * row, line[1] - side] } else { [line[0] - 8.0 - 8.0 * row, line[1] + side] }
}

/// The forward grid slot `k`.
pub fn grid_slot(k: usize) -> [f32; 2] {
    grid_slot_in(k, false)
}

/// `TrackPosMarkersAll.bin`: the chunk's body starts with 8 bytes of `0x11`. The forward markers, the backward grid, start
/// and finish line (the same line, heading -x) and the three split boundaries (shared by both ways).
pub fn markers_file() -> Vec<u8> {
    let pts = centreline();
    let mut body = vec![0x11u8; 8];
    let bam = |dir: [f32; 2]| {
        ((dir[1].atan2(dir[0]).rem_euclid(std::f32::consts::TAU)) / std::f32::consts::TAU * 65536.0) as u16
    };
    for (way, backward) in [("Forward", false), ("Backward", true)] {
        let heading = if backward { 32768 } else { 0 };
        for k in 0..GRID_SLOTS {
            let at = grid_slot_in(k, backward);
            body.extend(marker(&format!("{way}StartingPosition"), k as u32, [at[0], at[1], 0.0], heading));
        }
        let line = pts[START_POINT].at;
        body.extend(marker(&format!("{way}StartLine"), 0, [line[0], line[1], 0.0], heading));
        body.extend(marker(&format!("{way}FinishLine"), 0, [line[0], line[1], 0.0], heading));
    }
    for (k, q) in [1usize, 2, 3].into_iter().enumerate() {
        let at = pts[q * PER_QUARTER].at;
        body.extend(marker(
            &format!("SplitTimeBoundary{}", k + 1),
            0,
            [at[0], at[1], 0.0],
            bam(pts[q * PER_QUARTER].dir),
        ));
    }
    let mut o = Out::default();
    o.leaf(0x34146, &body);
    o.buf
}

/// The three files of `TRACKS/ROUTES<REGION>/`.
pub struct RouteFiles {
    pub paths: Vec<u8>,
    pub routes: Vec<u8>,
    pub markers: Vec<u8>,
}

pub fn build() -> RouteFiles {
    RouteFiles { paths: paths_file(), routes: routes_file(), markers: markers_file() }
}

/// The files of `TRACKS/ROUTES<REGION>/` by name: the forward and backward race routes (the same road; the control points
/// in reverse order for the backward one), free roam's routes and
/// paths (the same road with its traffic lanes: the loaders of explore mode and of a race read the same record layout).
pub fn named_files() -> Vec<(String, Vec<u8>)> {
    let r = build();
    vec![
        (format!("Paths{TRACK}.bin"), r.paths.clone()),
        (format!("Routes{TRACK}F.bin"), r.routes.clone()),
        (format!("Routes{TRACK}B.bin"), routes_file_backward()),
        ("PathsFreeRoam.bin".into(), r.paths),
        ("RoutesFreeRoam.bin".into(), routes_file_free_roam()),
        ("TrackPosMarkersAll.bin".into(), r.markers),
    ]
}
