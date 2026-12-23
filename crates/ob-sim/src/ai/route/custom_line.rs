//! A custom race's drawn AI line as a route record (docs/modding/map-editor.md, "AI line"): [`apply`] makes the
//! base race's own racing line unavailable to the racers and adds one record made from the line, and for a circuit a
//! race link from its last point to its first. The geometry ([`ob_map::tools::map::ai_line::curve`]) is the map
//! mod's; this part reads the route file's encoding, as the rest of the route layer does. Every other record stays
//! as the file has them. With no line nothing here runs.

use glam::Vec2;

use ob_formats::formats::route_data::{ControlPoint, Junction, PointGrid, RouteFile, RouteRecord};
use ob_map::tools::map::ai_line::{HALF_WIDTH, LINK_FLAGS, POINT_FLAGS, RECORD_FLAGS, RUN_ON, curve};

/// The control points of a drawn line: positions on `curve`, heights from `z`, half widths from `wide`, tangents along the curve, segment
/// lengths to the next point (a closed line's last to the first; an open line's last 0).
fn control_points(curve: &[Vec2], closed: bool, id: u16, z: &dyn Fn(Vec2) -> f32, wide: &dyn Fn(Vec2) -> f32) -> Vec<ControlPoint> {
    let n = curve.len();
    let next = |i: usize| if i + 1 < n { Some(curve[i + 1]) } else { closed.then(|| curve[0]) };
    let prev = |i: usize| if i > 0 { Some(curve[i - 1]) } else { closed.then(|| curve[n - 1]) };
    let heights: Vec<f32> = curve.iter().map(|&p| z(p)).collect();
    let mut coord = 0.0;
    (0..n)
        .map(|i| {
            let p = curve[i];
            let ahead = next(i).unwrap_or(p);
            let behind = prev(i).unwrap_or(p);
            let tangent = (ahead - behind).try_normalize().or_else(|| (ahead - p).try_normalize()).unwrap_or(Vec2::X);
            let length = ahead.distance(p);
            let dz = next(i).map_or(0.0, |_| heights[(i + 1) % n] - heights[i]);
            let c = ControlPoint {
                position: p.extend(heights[i]),
                coord,
                flags: u32::from(id) | POINT_FLAGS,
                length,
                half_width: [wide(p); 2],
                tangent,
                junctions: [0xFFFF; 2],
                bank: 0.0,
                grade: if length > 0.0 { (dz / length).clamp(-0.99, 0.99) } else { 0.0 },
                lane_position: [0; 10],
                lane_speed: [100; 10],
            };
            coord += length;
            c
        })
        .collect()
}

/// The record id the line takes: the highest free one under the route manager's 1500 slots (0x5DC).
fn free_id(f: &RouteFile) -> u16 {
    (1..0x5DCu16).rev().find(|id| !f.by_id.contains_key(id)).unwrap_or(0x5DB)
}

/// The route file `file` with the drawn `line` as the racers' racing line (at least two points; fewer leaves the
/// file as it is). `loops`: the race is a circuit, the line closes and a race link joins its end to its start.
/// The heights come from the file's own roads (the nearest control point's), read before its race records go.
pub fn apply(file: &mut RouteFile, line: &[Vec2], loops: bool) {
    put(file, line, loops, false);
}

/// [`apply`] for the middle of a road instead of a drawn line: the racers have the road's own width there, as far as a
/// drawn line's where it is wider and no narrower than a car needs.
pub fn follow(file: &mut RouteFile, line: &[Vec2], loops: bool) {
    put(file, line, loops, true);
}

/// Half of the narrowest road a racer is given, metres.
const NARROWEST: f32 = 2.5;
/// A control point this near a place is of its road, metres.
const ON_ROAD: f32 = 12.0;

fn put(file: &mut RouteFile, line: &[Vec2], loops: bool, road: bool) {
    if line.len() < 2 {
        return;
    }
    let mut points = line.to_vec();
    if !loops {
        // Past the finish the road goes on a little.
        let end = points[points.len() - 1];
        let dir = (end - points[points.len() - 2]).try_normalize().unwrap_or(Vec2::X);
        points.push(end + dir * RUN_ON);
    }
    let curve = curve(&points, loops);
    let id = free_id(file);
    let grid = PointGrid::new(file);
    let z = |p: Vec2| grid.nearest(file, p.extend(0.0)).map_or(0.0, |(r, c)| file.records[r].points[c].position.z);
    let wide = |p: Vec2| {
        let near = grid.nearest(file, p.extend(0.0)).filter(|_| road).map(|(r, c)| &file.records[r].points[c]);
        near.filter(|c| c.position.truncate().distance(p) <= ON_ROAD)
            .map_or(HALF_WIDTH, |c| c.half_width[0].min(c.half_width[1]).clamp(NARROWEST, HALF_WIDTH))
    };
    let mut cps = control_points(&curve, loops, id, &z, &wide);
    let slot = file.junctions.len();
    if loops && slot < 0xFFFE {
        let last = cps.len() - 1;
        cps[last].junctions[0] = slot as u16;
        // The link's target (+0x04 point, +0x08 record) and its own end (+0x06 point, +0x0A record).
        file.junctions.push(Junction {
            target_point: [0, last as i16],
            target_record: [id as i16, id as i16],
            flags: LINK_FLAGS,
            ..Default::default()
        });
    }
    let total = cps.last().map_or(0.0, |c| c.coord + c.length);
    let (mut lo, mut hi) = (Vec2::splat(f32::MAX), Vec2::splat(f32::MIN));
    for c in &cps {
        lo = lo.min(c.position.truncate());
        hi = hi.max(c.position.truncate());
    }
    let record = RouteRecord {
        id,
        name: "ObAiLine".into(),
        kind: 0,
        coord_range: (0.0, total),
        bounds: [lo.x - HALF_WIDTH, lo.y - HALF_WIDTH, hi.x + HALF_WIDTH, hi.y + HALF_WIDTH],
        flags: RECORD_FLAGS,
        fade: [false; 2],
        lanes: [true, true, false, false, false, false, false, false, false, false],
        points: cps,
    };
    // The base race's racing line is not driven any more: its points stop being start points for racers (bit 11);
    // every record, the traffic roads and the human's road (bit 27) stay as the file has them.
    for r in file.records.iter_mut().filter(|r| r.is_race()) {
        for c in &mut r.points {
            c.flags &= !0x800;
        }
    }
    file.records.push(record);
    file.record_tracks.push([0; 4]);
    file.by_id = file.records.iter().enumerate().map(|(i, r)| (r.id, i)).collect();
}


#[cfg(test)]
mod tests {
    use super::*;

    fn square() -> Vec<Vec2> {
        vec![Vec2::new(0.0, 0.0), Vec2::new(200.0, 0.0), Vec2::new(200.0, 200.0), Vec2::new(0.0, 200.0)]
    }

    #[test]
    fn a_line_takes_the_racers_from_the_base_racing_line_and_keeps_every_record() {
        let mut file = RouteFile::default();
        let base = RouteRecord {
            id: 7,
            name: "Base".into(),
            kind: 0,
            coord_range: (0.0, 10.0),
            bounds: [0.0; 4],
            flags: RECORD_FLAGS,
            fade: [false; 2],
            lanes: [true; 10],
            points: control_points(&[Vec2::new(0.0, 0.0), Vec2::new(5.0, 0.0)], false, 7, &|_| 4.0, &|_| 3.0),
        };
        file.by_id.insert(7, 0);
        file.records.push(base);
        file.record_tracks.push([0; 4]);
        apply(&mut file, &square(), true);
        assert_eq!(file.records.len(), 2, "the base record stays");
        assert!(file.records[0].points.iter().all(|c| c.flags & 0x800 == 0), "but no racer starts on it");
        assert_eq!(file.records[0].points[0].position.z, 4.0);
        assert_eq!(file.record_tracks.len(), 2);
        let r = &file.records[1];
        assert!(r.is_race() && r.points.iter().all(|c| c.flags & 0x800 != 0 && c.flags & 0x7FF == u32::from(r.id)));
        assert_eq!(file.by_id[&r.id], 1);
        // A circuit's end links to its start by a race link; a sprint's end has none and runs on.
        assert_eq!(file.junctions.len(), 1);
        let (id, point) = file.junctions[0].target();
        assert_eq!((id, point, file.junctions[0].kind()), (r.id as i16, 0, 2));
        assert_eq!(r.points.last().unwrap().junctions[0], 0);
        let mut sprint = RouteFile::default();
        apply(&mut sprint, &square(), false);
        assert!(sprint.junctions.is_empty());
        let last = sprint.records[0].points.last().unwrap();
        assert!(last.position.truncate().distance(Vec2::new(0.0, 200.0)) > RUN_ON - 1.0, "runs on past the last point");
        // Along a road of the file the racers have its width, off it a drawn line's.
        let mut on_road = RouteFile { records: vec![file.records[0].clone()], record_tracks: vec![[0; 4]], ..Default::default() };
        follow(&mut on_road, &[Vec2::ZERO, Vec2::new(5.0, 0.0), Vec2::new(90.0, 0.0)], false);
        let p = &on_road.records[1].points;
        assert_eq!((p[0].half_width, p.last().unwrap().half_width), ([3.0; 2], [HALF_WIDTH; 2]));
        // Fewer than two points: the file is as it was.
        let mut same = RouteFile::default();
        apply(&mut same, &square()[..1], false);
        assert!(same.records.is_empty() && same.junctions.is_empty());
    }

}
