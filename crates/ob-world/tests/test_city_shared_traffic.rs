//! Online shared traffic (#864) on the test city, two games in one process with no network and no game file: game A
//! runs the group's traffic (the owner), game B draws it (a member). What A sends goes to B as the server would pass it
//! on (every car, at once: the server's distance rule has its own tests in ob-server). B draws every car of A's at A's
//! place of `DRAW_DELAY_S` before, to the bit at each of A's sends; the same run at 30, 60, 120 and 200 drawn frames a
//! second leaves the same bits in both games. B driving into the traffic takes the car it hits; it rolls on in B, A
//! draws it from B's sends, and it comes back to A once it rests. B then becomes the owner (A leaves): it takes the
//! cars where it draws them, without a jump.

mod common;

use glam::{Vec2, Vec3};
use ob_core::frame_clock::TickClock;
use ob_core::game_rng::GameRng;
use ob_testcity::routes;
use ob_world::traffic::Traffic;
use ob_world::traffic::shared::{DRAW_DELAY_S, PeerSample, SharedCarState, SharedRole, cars_given, drop_shared, set_role};
use ob_world::world_loop::LoopInput;
use ob_world::{Roam, RoamEnv, World};
use std::collections::{BTreeMap, BTreeSet};

/// A free-roam world on the city with its traffic; `fill`: the set-up's fill places cars (A), or the pool stays
/// parked (B: a member's own traffic would only be handed over).
fn roam_world(root: &std::path::Path, fill: bool, at: Option<(Vec3, f32)>) -> World {
    let ai = common::ai_data();
    let track = common::track(8);
    let types = common::car_types(root);
    let (start, heading) =
        at.unwrap_or_else(|| ob_map::frontend::career::load_route(root, &track, false).unwrap().grid[0]);
    let w = common::world_at(root, start, heading);
    let mut traffic = Traffic::load(
        root,
        ob_testcity::REGION,
        ("RoutesFreeRoam.bin", "PathsFreeRoam.bin"),
        &types,
        Some(&track),
        Some(&ai.tuning),
        Some(&ai.bounds),
        start,
        ob_sim::ai::traffic::FREE_ROAM_LEVEL,
        false,
        0,
    )
    .unwrap();
    traffic.fill_step = 30.0;
    let mut rng = GameRng::seeded(7);
    let pool = traffic.pool_len();
    let plan =
        ob_world::traffic::place::traffic_fill_plan(&traffic, pool, start.truncate(), &[], None, false, &mut rng);
    traffic.populate(root, &types, &mut rng).unwrap();
    if fill {
        ob_world::traffic::place::traffic_fill_apply(&w.drive.world, &mut traffic, plan, false, None);
    }
    let roam = Roam {
        traffic: Some(traffic),
        encounters: None,
        style: None,
        camera: None,
        env: RoamEnv {
            ai: Some(ai),
            route_triggers: Default::default(),
            tricks: Vec::new(),
            metric: false,
            challenge: false,
            outrun_road_gap: false,
            career: None,
            resets: Default::default(),
        },
    };
    let stamps = w.stamps;
    World::from_roam(w.drive.into_inner(), roam, None, None, rng, stamps, Default::default())
}

fn traffic(w: &mut World) -> &mut Traffic {
    w.roam.as_mut().unwrap().traffic.as_mut().unwrap()
}

fn role(w: &mut World, r: SharedRole, me: u32, names: &[String]) {
    let World { drive, roam, .. } = w;
    set_role(&drive.world, roam.as_mut().unwrap().traffic.as_mut().unwrap(), r, me, names, 0.0);
}

fn names(root: &std::path::Path) -> Vec<String> {
    common::car_types(root).iter().map(|t| t.name.clone()).collect()
}

/// The pose a game's player car sends (its time on the shared clock).
fn pose(w: &World, time_s: f64) -> PeerSample {
    let s = &w.drive.state;
    PeerSample { time_s, position: s.position, velocity: s.velocity, forward: s.orientation * Vec3::X }
}

fn clock(w: &mut World) -> f64 {
    traffic(w).shared.as_ref().unwrap().clock_s
}

/// What one game drew: each shared car's place, by identity.
type Drawn = BTreeMap<u32, [u32; 3]>;

fn drawn(w: &mut World) -> Drawn {
    traffic(w)
        .cars
        .iter()
        .filter(|c| c.remote)
        .map(|c| (c.shared_id, [c.state.position.x, c.state.position.y, c.state.position.z].map(f32::to_bits)))
        .collect()
}

#[derive(Debug, PartialEq)]
struct End {
    /// A's cars at the end (identity, place bits), B's drawn cars, both players.
    a: Drawn,
    b: Drawn,
    me: [[u32; 3]; 2],
    /// Sends from A checked against B's drawing, and cars compared.
    checks: (usize, usize),
}

fn own_cars(w: &mut World) -> Drawn {
    traffic(w)
        .cars
        .iter()
        .filter(|c| !c.remote && c.lane.is_some() && c.shared_id != 0)
        .map(|c| (c.shared_id, [c.state.position.x, c.state.position.y, c.state.position.z].map(f32::to_bits)))
        .collect()
}

/// A and B in one group for `secs` seconds at `fps`; B's player holds `b_input`.
fn pair(root: &std::path::Path, fps: u64, secs: u64, b_input: &LoopInput) -> End {
    let names = names(root);
    let mut a = roam_world(root, true, None);
    let mut b = roam_world(root, false, None);
    role(&mut a, SharedRole::Owner { group: 1, epoch: 1, held: BTreeSet::new() }, 1, &names);
    role(&mut b, SharedRole::Member { group: 1, epoch: 1, mine: BTreeSet::new() }, 2, &names);
    let model = traffic(&mut a).cars[0].car.clone();
    traffic(&mut b).shared.as_mut().unwrap().models.insert(0, model.clone());
    for (i, n) in names.iter().enumerate() {
        if *n == model.car_type.name {
            traffic(&mut b).shared.as_mut().unwrap().models.insert(i as u16, model.clone());
            traffic(&mut a).shared.as_mut().unwrap().models.insert(i as u16, model.clone());
        }
    }
    let (mut ca, mut cb) = (TickClock::default(), TickClock::default());
    let stand = LoopInput::default();
    // A's sends by time: what B must draw when its draw time comes to them.
    let mut sent: BTreeMap<u64, Vec<SharedCarState>> = BTreeMap::new();
    let mut checks = (0, 0);
    let mut checked = BTreeSet::new();
    let mut ticks = 0u64;
    let key = |t: f64| (t * 600.0).round() as u64;
    while ticks < secs * 60 {
        let n = (a.advance_frame(&mut ca, 1_000_000_000 / fps, &stand) * 60.0).round() as u64;
        b.advance_frame(&mut cb, 1_000_000_000 / fps, b_input);
        ticks += n;
        // The exchange after the frame, as the network would: A's cars to B, B's (taken cars) to A, the poses.
        let (ta, tb) = (clock(&mut a), clock(&mut b));
        let pb = pose(&b, tb);
        traffic(&mut a).shared.as_mut().unwrap().push_peer(2, pb);
        let out_a = std::mem::take(&mut traffic(&mut a).shared.as_mut().unwrap().out);
        let out_b = std::mem::take(&mut traffic(&mut b).shared.as_mut().unwrap().out);
        for (t, cars) in out_a.batches {
            sent.insert(key(t), cars.clone());
            traffic(&mut b).shared.as_mut().unwrap().push_batch(t, &cars);
        }
        for (t, cars) in out_b.batches {
            traffic(&mut a).shared.as_mut().unwrap().push_batch(t, &cars);
        }
        // B takes what it hit; the server tells A it is held, and gives it back to A when B is done with it.
        if !out_b.takes.is_empty() {
            let held: BTreeSet<u32> = out_b.takes.iter().copied().collect();
            let held_now = &traffic(&mut a).shared.as_ref().unwrap().held_elsewhere;
            let held: BTreeSet<u32> = held.union(held_now).copied().collect();
            role(&mut a, SharedRole::Owner { group: 1, epoch: 2, held }, 1, &names);
        }
        if !out_b.gives.is_empty() {
            let World { drive, roam, .. } = &mut a;
            cars_given(&drive.world, roam.as_mut().unwrap().traffic.as_mut().unwrap(), &out_b.gives);
        }
        assert!(out_a.takes.is_empty() && out_a.gives.is_empty(), "the owner takes nothing");
        // B's drawing at its draw time equals A's send of that time, car for car, to the bit.
        let at = tb - DRAW_DELAY_S;
        let _ = ta;
        if let Some(cars) = sent.get(&key(at)) {
            let held = traffic(&mut b).shared.as_ref().unwrap().mine.clone();
            let want: Drawn = cars
                .iter()
                .filter(|c| !held.contains(&c.id))
                .map(|c| (c.id, [c.position.x, c.position.y, c.position.z].map(f32::to_bits)))
                .collect();
            let got = drawn(&mut b);
            let got: Drawn = got.into_iter().filter(|(id, _)| want.contains_key(id)).collect();
            assert_eq!(got, want, "B draws A's cars of {at:.3} s at {fps} fps");
            // Counted once per send (at a high frame rate several frames draw the same tick).
            if checked.insert(key(at)) {
                checks.0 += 1;
                checks.1 += want.len();
            }
        }
    }
    let me = [&a, &b].map(|w| {
        let p = w.drive.state.position;
        [p.x, p.y, p.z].map(f32::to_bits)
    });
    End { a: own_cars(&mut a), b: drawn(&mut b), me, checks }
}

#[test]
fn a_member_draws_the_owners_traffic_to_the_bit_at_every_frame_rate() {
    let root = common::folder("shared-traffic");
    let stand = LoopInput::default();
    let runs: Vec<(u64, End)> =
        [30u64, 60, 120, 200].into_iter().map(|fps| (fps, pair(&root, fps, 60, &stand))).collect();
    let first = &runs[0].1;
    assert!(first.a.len() >= 3, "A runs traffic: {:?}", first.a);
    assert!(first.checks.0 >= 550 && first.checks.1 >= 2000, "B was checked against A's sends: {:?}", first.checks);
    for (fps, r) in &runs {
        assert_eq!(r, first, "{fps} fps differs from 30 fps");
    }
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_member_that_hits_a_shared_car_takes_it_and_gives_it_back() {
    let root = common::folder("shared-traffic-hit");
    let names = names(&root);
    let mut a = roam_world(&root, true, None);
    // B on the start straight right behind A's first car, driving into it.
    let target =
        traffic(&mut a).cars.iter().find(|c| c.lane.is_some()).map(|c| (c.state.position, c.state.heading())).unwrap();
    let back = Vec2::from_angle(target.1).extend(0.0) * -25.0;
    let mut b = roam_world(&root, false, Some((target.0 + back, target.1)));
    role(&mut a, SharedRole::Owner { group: 1, epoch: 1, held: BTreeSet::new() }, 1, &names);
    role(&mut b, SharedRole::Member { group: 1, epoch: 1, mine: BTreeSet::new() }, 2, &names);
    let model = traffic(&mut a).cars[0].car.clone();
    for (i, n) in names.iter().enumerate() {
        if *n == model.car_type.name {
            traffic(&mut b).shared.as_mut().unwrap().models.insert(i as u16, model.clone());
            traffic(&mut a).shared.as_mut().unwrap().models.insert(i as u16, model.clone());
        }
    }
    let (mut ca, mut cb) = (TickClock::default(), TickClock::default());
    let gas = LoopInput { held: 1 << ob_sim::pad::act::THROTTLE, ..Default::default() };
    let stand = LoopInput::default();
    let (mut took, mut gave, mut drawn_at_a) = (BTreeSet::<u32>::new(), BTreeSet::<u32>::new(), false);
    for frame in 0..60 * 40 {
        a.advance_frame(&mut ca, 1_000_000_000 / 60, &stand);
        // B drives for 8 s, then stands.
        b.advance_frame(&mut cb, 1_000_000_000 / 60, if frame < 60 * 8 { &gas } else { &stand });
        let tb = clock(&mut b);
        let pb = pose(&b, tb);
        traffic(&mut a).shared.as_mut().unwrap().push_peer(2, pb);
        let out_a = std::mem::take(&mut traffic(&mut a).shared.as_mut().unwrap().out);
        let out_b = std::mem::take(&mut traffic(&mut b).shared.as_mut().unwrap().out);
        for (t, cars) in out_a.batches {
            traffic(&mut b).shared.as_mut().unwrap().push_batch(t, &cars);
        }
        for (t, cars) in &out_b.batches {
            traffic(&mut a).shared.as_mut().unwrap().push_batch(*t, cars);
        }
        if !out_b.takes.is_empty() {
            took.extend(out_b.takes.iter().copied());
            role(&mut a, SharedRole::Owner { group: 1, epoch: 2, held: took.clone() }, 1, &names);
            // A no longer runs them: they are drawn from B's sends.
            for id in &out_b.takes {
                let c = traffic(&mut a).cars.iter().find(|c| c.shared_id == *id).expect("A still has the car");
                assert!(c.remote, "A draws the car B took");
            }
        }
        if took.iter().any(|id| {
            traffic(&mut a).cars.iter().any(|c| c.shared_id == *id && c.remote)
                && traffic(&mut b).cars.iter().any(|c| c.shared_id == *id && !c.remote && c.state.melo.is_some())
        }) {
            drawn_at_a = true;
        }
        if !out_b.gives.is_empty() {
            let back: BTreeSet<u32> = out_b.gives.iter().map(|c| c.id).collect();
            assert!(back.is_subset(&took), "B gives back only cars it took: {back:?} of {took:?}");
            took = took.difference(&back).copied().collect();
            role(&mut a, SharedRole::Owner { group: 1, epoch: 3, held: took.clone() }, 1, &names);
            let World { drive, roam, .. } = &mut a;
            cars_given(&drive.world, roam.as_mut().unwrap().traffic.as_mut().unwrap(), &out_b.gives);
            for id in &back {
                let c = traffic(&mut a).cars.iter().find(|c| c.shared_id == *id).expect("A has it back");
                assert!(!c.remote, "A runs the car again");
            }
            gave.extend(back);
        }
    }
    assert!(!gave.is_empty() || !took.is_empty(), "B hit a shared car and took it");
    assert!(drawn_at_a, "A drew the taken car while B ran it");
    assert!(!gave.is_empty(), "a taken car went back to A once it rested");
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_new_owner_takes_the_cars_where_it_draws_them() {
    let root = common::folder("shared-traffic-handover");
    let names = names(&root);
    let mut a = roam_world(&root, true, None);
    let mut b = roam_world(&root, false, None);
    role(&mut a, SharedRole::Owner { group: 1, epoch: 1, held: BTreeSet::new() }, 1, &names);
    role(&mut b, SharedRole::Member { group: 1, epoch: 1, mine: BTreeSet::new() }, 2, &names);
    let model = traffic(&mut a).cars[0].car.clone();
    for (i, n) in names.iter().enumerate() {
        if *n == model.car_type.name {
            traffic(&mut b).shared.as_mut().unwrap().models.insert(i as u16, model.clone());
        }
    }
    let (mut ca, mut cb) = (TickClock::default(), TickClock::default());
    let stand = LoopInput::default();
    for _ in 0..60 * 10 {
        a.advance_frame(&mut ca, 1_000_000_000 / 60, &stand);
        b.advance_frame(&mut cb, 1_000_000_000 / 60, &stand);
        let out_a = std::mem::take(&mut traffic(&mut a).shared.as_mut().unwrap().out);
        for (t, cars) in out_a.batches {
            traffic(&mut b).shared.as_mut().unwrap().push_batch(t, &cars);
        }
    }
    let before: BTreeMap<u32, (Vec3, Vec3)> = traffic(&mut b)
        .cars
        .iter()
        .filter(|c| c.remote)
        .map(|c| (c.shared_id, (c.state.position, c.state.velocity)))
        .collect();
    assert!(before.len() >= 3, "B draws A's cars: {}", before.len());
    // A is gone: B is alone now and runs every car it drew, from where it drew it.
    role(&mut b, SharedRole::Alone, 2, &names);
    assert!(traffic(&mut b).shared.is_none(), "alone: no shared state, the native step");
    b.advance_frame(&mut cb, 1_000_000_000 / 60, &stand);
    let t = traffic(&mut b);
    for (id, (p, v)) in &before {
        let c = t.cars.iter().find(|c| c.shared_id == *id).unwrap_or_else(|| panic!("car {id} kept"));
        assert!(!c.remote, "B runs car {id}");
        let moved = c.state.position.distance(*p);
        assert!(moved <= v.length() / 60.0 + 0.3, "car {id} jumped {moved} m at the handover");
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// #771: the shared world's server is lost. Nothing another game or the server owns stays: the cars B drew from A's
/// feed go, B's own cars stay where they are with no shared identity, there is no shared state, and B's player car does
/// not move at the loss (the same bits before and after the drop). A owner that loses the server keeps its own cars.
#[test]
fn a_lost_server_leaves_only_the_games_own_traffic() {
    let root = common::folder("shared-traffic-lost");
    let names = names(&root);
    let mut a = roam_world(&root, true, None);
    let mut b = roam_world(&root, true, None);
    role(&mut a, SharedRole::Owner { group: 1, epoch: 1, held: BTreeSet::new() }, 1, &names);
    role(&mut b, SharedRole::Member { group: 1, epoch: 1, mine: BTreeSet::new() }, 2, &names);
    let model = traffic(&mut a).cars[0].car.clone();
    for (i, n) in names.iter().enumerate() {
        if *n == model.car_type.name {
            traffic(&mut b).shared.as_mut().unwrap().models.insert(i as u16, model.clone());
        }
    }
    let (mut ca, mut cb) = (TickClock::default(), TickClock::default());
    let stand = LoopInput::default();
    for _ in 0..60 * 10 {
        a.advance_frame(&mut ca, 1_000_000_000 / 60, &stand);
        b.advance_frame(&mut cb, 1_000_000_000 / 60, &stand);
        let out_a = std::mem::take(&mut traffic(&mut a).shared.as_mut().unwrap().out);
        for (t, cars) in out_a.batches {
            traffic(&mut b).shared.as_mut().unwrap().push_batch(t, &cars);
        }
        let _ = std::mem::take(&mut traffic(&mut b).shared.as_mut().unwrap().out);
    }
    assert!(traffic(&mut b).cars.iter().filter(|c| c.remote).count() >= 3, "B draws A's cars");
    let own_a = traffic(&mut a).cars.iter().filter(|c| !c.remote && c.lane.is_some()).count();
    let me = b.drive.state.position;
    drop_shared(traffic(&mut b));
    drop_shared(traffic(&mut a));
    for (w, who) in [(&mut a, "A"), (&mut b, "B")] {
        let t = traffic(w);
        assert!(t.shared.is_none(), "{who}: no shared state");
        assert!(t.cars.iter().all(|c| !c.remote && c.shared_id == 0), "{who}: only its own cars, as offline");
    }
    assert_eq!(traffic(&mut a).cars.iter().filter(|c| c.lane.is_some()).count(), own_a, "the owner keeps its cars");
    assert_eq!(b.drive.state.position, me, "the player is where it was");
    // And it drives on offline: the native step, no shared state coming back.
    for _ in 0..60 {
        b.advance_frame(&mut cb, 1_000_000_000 / 60, &stand);
    }
    assert!(traffic(&mut b).shared.is_none() && traffic(&mut b).cars.iter().all(|c| !c.remote));
    let _ = std::fs::remove_dir_all(&root);
}

/// Nothing changes offline: a world whose traffic was never shared has no shared state, and the line's checks of the
/// test city's free roam (test_city_traffic.rs) hold its bits.
#[test]
fn offline_traffic_has_no_shared_state() {
    let root = common::folder("shared-traffic-offline");
    let mut w = roam_world(&root, true, None);
    let mut c = TickClock::default();
    for _ in 0..120 {
        w.advance_frame(&mut c, 1_000_000_000 / 60, &LoopInput::default());
    }
    let t = traffic(&mut w);
    assert!(t.shared.is_none() && t.pool_cap.is_none());
    assert!(t.cars.iter().all(|c| !c.remote && c.shared_id == 0), "offline cars carry no shared identity");
    let _ = routes::HALF_WIDTH;
    let _ = std::fs::remove_dir_all(&root);
}
