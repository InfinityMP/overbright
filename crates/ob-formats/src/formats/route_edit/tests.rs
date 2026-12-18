use super::graph::{Moves, extend, lines};
use super::network::{Trouble, Use, apply};
use super::*;
use crate::formats::ai_routes::RouteFile;
use crate::formats::roads::{RoadNet, Segment, TrackList};

#[path = "town.rs"]
mod town;
use town::town;

fn p(x: f32, y: f32) -> RoadPoint {
    RoadPoint { position: [x, y, 0.0], width: [7.0, 7.0] }
}

fn road(id: &str, points: &[RoadPoint], start: Option<u16>, end: Option<u16>) -> RoadEdit {
    RoadEdit::Road {
        id: id.into(),
        points: points.to_vec(),
        lanes: Lanes::two_way(),
        start: start.map(RoadKey::Original),
        end: end.map(RoadKey::Original),
    }
}

#[test]
fn keys_are_numbers_or_ids() {
    assert_eq!("469".parse::<RoadKey>(), Ok(RoadKey::Original(469)));
    assert_eq!("by-pass".parse::<RoadKey>(), Ok(RoadKey::Added("by-pass".into())));
    assert!(
        "By Pass".parse::<RoadKey>().is_err() && "".parse::<RoadKey>().is_err() && "99999".parse::<PointKey>().is_err()
    );
}

#[test]
fn without_an_edit_that_fits_the_file_stays_byte_for_byte() {
    let d = town();
    assert_eq!(apply(&d, &[], Use::OpenWorld).bytes, d);
    let off = RoadEdit::Point {
        road: 1,
        point: 3,
        at: [61.0, 0.0],
        position: Some([61.0, 5.0, 0.0]),
        width: None,
        remove: false,
    };
    let r = apply(&d, &[off], Use::OpenWorld);
    assert_eq!(
        (r.bytes, r.changed, r.troubles),
        (d.clone(), false, vec![(0, Trouble::Missing)]),
        "the point is elsewhere in this data"
    );
    // Read and written without a change, the file is the same bytes.
    let same = RoadEdit::Lanes {
        road: RoadKey::Original(1),
        at: [0.0, 0.0],
        lanes: Lanes { forward: vec![3.0], backward: vec![-3.0], speed: Some(20.0), racers: None },
    };
    assert_eq!(apply(&d, &[same], Use::OpenWorld).bytes.len(), d.len());
}

#[test]
fn a_moved_and_an_inserted_point_bend_the_road() {
    let d = town();
    let edits = [
        RoadEdit::Point {
            road: 1,
            point: 3,
            at: [60.0, 0.0],
            position: Some([60.0, 12.0, 4.0]),
            width: Some([5.0, 6.0]),
            remove: false,
        },
        RoadEdit::Insert {
            id: "x".into(),
            road: 1,
            after: 5,
            at: [100.0, 0.0],
            position: [110.0, 8.0, 0.0],
            width: [9.0, 9.0],
        },
        RoadEdit::Point { road: 1, point: 8, at: [160.0, 0.0], position: None, width: None, remove: true },
    ];
    let r = apply(&d, &edits, Use::OpenWorld);
    assert!(r.troubles.is_empty(), "{:?}", r.troubles);
    let f = RouteFile::parse(&r.bytes);
    let pts = &f.records[0].points;
    assert_eq!(pts.len(), 21);
    assert_eq!(pts[3].position, Vec3::new(60.0, 12.0, 4.0));
    assert_eq!(pts[3].half_width, [5.0, 6.0]);
    assert_eq!(pts[6].position.truncate(), Vec2::new(110.0, 8.0));
    for w in pts.windows(2) {
        let d = w[1].position.truncate() - w[0].position.truncate();
        assert!((w[0].length - d.length()).abs() < 0.01 && w[0].tangent.distance(d.normalize()) < 0.01, "{w:?}");
    }
    assert!((pts[2].grade - 4.0 / pts[2].length).abs() < 0.01);
    // The other street is as it was.
    assert_eq!(f.records[1].points.len(), 21);
}

/// Every walk along a file from any point, taking each junction in turn, ends at a road's end or comes back, and
/// each junction stands on its own point and leads to a point a few metres on.
fn sound(f: &RouteFile) {
    let mut seen = vec![0; f.junctions.len()];
    for (r, rec) in f.records.iter().enumerate() {
        for (k, c) in rec.points.iter().enumerate() {
            assert_eq!(c.flags & 0x7FF, u32::from(rec.id));
            for j in f.junctions_at(c) {
                seen[j] += 1;
                let jn = f.junctions[j];
                assert_eq!(
                    (jn.target_record[1], jn.target_point[1]),
                    (rec.id as i16, k as i16),
                    "junction {j} names its own point"
                );
                let (tr, tp) = jn.target();
                let t = &f.records[f.record(tr).unwrap()].points[tp as usize];
                assert!(
                    t.position.distance(c.position) < 20.0,
                    "record {r} point {k}: {} m",
                    t.position.distance(c.position)
                );
            }
        }
    }
    assert!(seen.iter().all(|&n| n == 1), "every junction belongs to one point");
}

#[test]
fn an_added_road_joins_both_streets_each_way() {
    let d = town();
    // From the middle of street 1's first half to the middle of street 2's far half.
    let e = road("link", &[p(100.0, 0.0), p(110.0, 60.0), p(200.0, 100.0)], Some(1), Some(2));
    let r = apply(&d, std::slice::from_ref(&e), Use::OpenWorld);
    assert_eq!(r.made, vec![(RoadKey::Added("link".into()), 3)]);
    assert!(r.troubles.is_empty(), "{:?}", r.troubles);
    let mut f = RouteFile::parse(&r.bytes);
    sound(&f);
    assert_eq!(f.intersections.len(), 2, "the traffic takes turns where it crosses");
    let new = f.record(3).unwrap();
    let leaving = |f: &RouteFile, r: usize| {
        f.records[r]
            .points
            .iter()
            .flat_map(|c| f.junctions_at(c).collect::<Vec<_>>())
            .map(|j| f.junctions[j].target().0)
            .collect::<Vec<_>>()
    };
    assert_eq!(leaving(&f, new).iter().filter(|&&t| t == 1).count(), 2, "left and right into street 1");
    assert_eq!(leaving(&f, new).iter().filter(|&&t| t == 2).count(), 2);
    assert_eq!(leaving(&f, 0), [3, 3], "from both ways of street 1");
    // The open world's preparation keeps the road drivable from end to end.
    f.finalize_free_roam(&[]);
    let marks = |r: usize| f.records[r].points.iter().filter(|c| c.flags >> 25 & 0xF == 0xF).count();
    assert!(marks(new) + 2 >= f.records[new].points.len(), "{} of {}", marks(new), f.records[new].points.len());
    // The same edits give the same file.
    assert_eq!(apply(&d, &[e], Use::OpenWorld).bytes, r.bytes);
}

#[test]
fn a_road_without_a_way_on_is_a_dead_end_that_can_be_driven() {
    let d = town();
    let r = apply(&d, &[road("pier", &[p(100.0, 0.0), p(100.0, 80.0)], Some(1), None)], Use::OpenWorld);
    assert_eq!(r.troubles, vec![(0, Trouble::DeadEnd(true))]);
    let mut f = RouteFile::parse(&r.bytes);
    sound(&f);
    f.finalize_free_roam(&[]);
    let new = f.record(3).unwrap();
    assert!(f.records[new].points.iter().any(|c| c.flags >> 25 & 3 == 3), "traffic and the GPS may use it");
    let far = apply(&d, &[road("pier", &[p(100.0, 60.0), p(100.0, 80.0)], Some(1), None)], Use::OpenWorld);
    assert!(far.troubles.contains(&(0, Trouble::Far(false))));
}

#[test]
fn a_race_file_takes_only_the_roads_that_hang_on_it_and_no_racer_turns_off() {
    let d = town();
    let edits = [
        road("a", &[p(100.0, 0.0), p(100.0, 80.0)], Some(1), None),
        RoadEdit::Road {
            id: "b".into(),
            points: vec![p(100.0, 40.0), p(150.0, 40.0)],
            lanes: Lanes::two_way(),
            start: Some(RoadKey::Added("a".into())),
            end: None,
        },
        road("elsewhere", &[p(900.0, 0.0), p(900.0, 80.0)], Some(77), None),
    ];
    let r = apply(&d, &edits, Use::Race);
    let names: Vec<String> = r.made.iter().map(|m| m.0.to_string()).collect();
    assert_eq!(names, ["a", "b"], "the road of another part of town is not in this race");
    assert!(r.troubles.is_empty());
    let f = RouteFile::parse(&r.bytes);
    sound(&f);
    let mut turns = 0;
    for j in &f.junctions {
        if j.target().0 > 2 && j.target_record[1] <= 2 {
            assert_eq!(j.flags & 0xF, 7, "the racers stay on the course");
            // Right turns only: no car cuts across the other way's lanes.
            turns += usize::from(j.flags >> 4 & 0xF != 7);
        }
    }
    assert_eq!(turns, 1, "the traffic turns off into the road that leaves street 1");
}

#[test]
fn split_lanes_and_removal() {
    let d = town();
    let edits = [
        RoadEdit::Split { id: "east".into(), road: 1, point: 15, at: [300.0, 0.0] },
        RoadEdit::Lanes {
            road: RoadKey::Added("east".into()),
            at: [300.0, 0.0],
            lanes: Lanes { forward: vec![2.0, 5.0], backward: vec![], speed: Some(12.0), racers: Some(false) },
        },
        RoadEdit::Remove { road: RoadKey::Original(2), at: [200.0, -200.0] },
    ];
    let r = apply(&d, &edits, Use::OpenWorld);
    assert!(r.troubles.is_empty(), "{:?}", r.troubles);
    let f = RouteFile::parse(&r.bytes);
    sound(&f);
    assert_eq!(f.records.iter().map(|r| (r.id, r.points.len())).collect::<Vec<_>>(), [(1, 16), (3, 6)]);
    let east = &f.records[1];
    assert_eq!(east.lanes[2..], [false, true, true, false, false, false, false, false]);
    assert_eq!(f.records[0].lanes[2..], [false, false, true, false, false, false, true, false]);
    let c = &east.points[1];
    assert!(
        (f32::from(c.lane_position[3]) / 128.0 * 8.0 - 2.0).abs() < 0.05
            && (f32::from(c.lane_position[4]) / 128.0 * 8.0 - 5.0).abs() < 0.05
    );
    assert_eq!((c.lane_speed[3], c.lane_speed[4]), (12, 12));
    assert_eq!(east.flags >> 10 & 1, 1, "opponents stay off it");
    // In a race's own file a removed street stays under the race, without traffic.
    let race = RouteFile::parse(&apply(&d, &edits[2..], Use::Race).bytes);
    assert_eq!(race.records.len(), 2);
    assert!(race.records[1].lanes[2..].iter().all(|l| !l));
}

#[test]
fn two_streets_joined_where_they_cross() {
    let d = town();
    let e = RoadEdit::Join { id: "x".into(), a: RoadKey::Original(1), b: RoadKey::Original(2), at: [200.0, 3.0] };
    let r = apply(&d, std::slice::from_ref(&e), Use::OpenWorld);
    assert!(r.troubles.is_empty());
    let f = RouteFile::parse(&r.bytes);
    sound(&f);
    assert_eq!(f.junctions.len(), 8, "from each of four ways in, left and right");
    assert_eq!(f.intersections.len(), 1);
    let x = f.intersections[0];
    for road in 0..2 {
        let (r, c) = f.crossing_point(&x, road).unwrap();
        assert_eq!(f.intersection_at(&f.records[r].points[c]), Some(0));
    }
    let apart = RoadEdit::Join { id: "x".into(), a: RoadKey::Original(1), b: RoadKey::Original(2), at: [10.0, 0.0] };
    assert_eq!(apply(&d, &[apart], Use::OpenWorld).troubles, vec![(0, Trouble::Apart)]);
}

/// A graph of one long street with the nodes beside street 1.
fn street() -> RoadNet {
    let n = 41;
    RoadNet {
        nodes: (0..n).map(|k| (Vec2::new(k as f32 * 10.0, 2.0), 0)).collect(),
        links: vec![(30, 60, [-1; 3]); n],
        along: vec![0.0; n],
        segments: vec![Segment {
            first: 0,
            end: n,
            length: 400.0,
            spline_length: 400.0,
            exits: [Vec::new(), Vec::new()],
            barriers: Vec::new(),
            tracks: TrackList::default(),
        }],
        ..Default::default()
    }
}

#[test]
fn a_race_finds_its_way_over_an_added_road_and_back() {
    let mut net = street();
    let way = |net: &RoadNet, pts: &[Vec2]| net.route(pts, false).map(|r| net.polyline(&r));
    let across = [Vec2::new(20.0, 0.0), Vec2::new(200.0, 80.0), Vec2::new(390.0, 0.0)];
    let detour = road("detour", &[p(100.0, 0.0), p(120.0, 70.0), p(280.0, 80.0), p(300.0, 0.0)], Some(1), Some(1));
    extend(&mut net, &[detour], &lines(&town()));
    assert_eq!(net.segments.len(), 4, "the street is cut in three, the new road is the fourth");
    for (k, s) in net.segments.iter().enumerate() {
        assert!((s.first..s.end).all(|j| net.nodes[j].1 == k), "segment {k} owns its nodes");
        for (e, d) in s.exits.iter().enumerate().flat_map(|(e, l)| l.iter().map(move |x| (e, *x))) {
            let here = net.nodes[if e == 0 { s.first } else { s.end - 1 }].0;
            let t = &net.segments[d.0];
            let there = net.nodes[if d.1 == 0 { t.first } else { t.end - 1 }].0;
            assert!(here.distance(there) < 15.0, "{k} {e} → {d:?}");
        }
    }
    let line = way(&net, &across).expect("a way over the new road");
    assert!(line.iter().any(|q| q.y > 60.0), "{line:?}");
    assert!(line.first().unwrap().x < 1.0 && line.last().unwrap().x > 399.0);
    let back: Vec<Vec2> = across.iter().rev().copied().collect();
    assert!(way(&net, &back).is_some());
    // Straight on is still the shorter way.
    let direct = way(&net, &[across[0], across[2]]).unwrap();
    assert!(direct.iter().all(|q| q.y < 10.0));
    // With the middle of street 1 taken out the street is shut.
    let mut shut = street();
    extend(&mut shut, &[RoadEdit::Remove { road: RoadKey::Original(1), at: [0.0, 0.0] }], &lines(&town()));
    assert!(shut.route(&[across[0], across[2]], false).is_none());
}

#[test]
fn the_race_graph_moves_with_the_street() {
    let d = town();
    let edits: Vec<RoadEdit> = (4..=6)
        .map(|k| RoadEdit::Point {
            road: 1,
            point: k,
            at: [k as f32 * 20.0, 0.0],
            position: Some([k as f32 * 20.0, 10.0, 0.0]),
            width: None,
            remove: false,
        })
        .collect();
    let m = Moves::new(&d, &edits);
    assert!(m.carry(Vec2::new(100.0, 3.0)).distance(Vec2::new(100.0, 13.0)) < 0.1);
    assert!(
        m.carry(Vec2::new(70.0, 3.0)).distance(Vec2::new(70.0, 8.0)) < 0.2,
        "half way between a kept and a moved point: {:?}",
        m.carry(Vec2::new(70.0, 3.0))
    );
    assert_eq!(m.carry(Vec2::new(300.0, 3.0)), Vec2::new(300.0, 3.0));
    assert_eq!(m.carry(Vec2::new(202.0, 60.0)), Vec2::new(202.0, 60.0), "another street's node stays");
    assert!(Moves::new(&d, &[road("a", &[p(0.0, 0.0), p(9.0, 0.0)], None, None)]).is_empty());
}

#[test]
fn a_list_is_checked_as_a_whole() {
    let ok = [
        road("a", &[p(0.0, 0.0), p(90.0, 0.0)], Some(1), None),
        RoadEdit::Join { id: "j".into(), a: RoadKey::Added("a".into()), b: RoadKey::Original(4), at: [0.0, 0.0] },
    ];
    assert_eq!(check_list(&ok), Ok(()));
    let bad = |e: RoadEdit| check_list(&[ok[0].clone(), e]).unwrap_err();
    assert!(bad(ok[0].clone()).1.contains("twice"));
    assert!(
        bad(RoadEdit::Join { id: "j".into(), a: RoadKey::Added("zz".into()), b: RoadKey::Original(4), at: [0.0, 0.0] })
            .1
            .contains("no road `zz`")
    );
    assert!(
        bad(RoadEdit::Remove { road: RoadKey::Added("a".into()), at: [0.0, 0.0] }).1.contains("no road"),
        "an added road is deleted, not removed"
    );
    assert!(bad(RoadEdit::Split { id: "s".into(), road: 1, point: 0, at: [0.0, 0.0] }).1.contains("between its ends"));
    assert!(bad(road("b", &[p(0.0, 0.0)], None, None)).1.contains("2 to"));
    let e = Lanes::even(2, 1, 8.0);
    assert_eq!((e.forward, e.backward), (vec![2.0, 6.0], vec![-2.0]));
    assert_eq!(Lanes::even(2, 0, 8.0).forward, vec![-2.0, 2.0]);
}
