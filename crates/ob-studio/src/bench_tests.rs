use super::*;
use ob_asset_format::records as rec;

fn set(r: &mut [u8], key: &str, v: f64) {
    rec::write(rec::field(rec::CAR, key).unwrap(), r, v);
}

fn car_record(name: &str, k: f64) -> Vec<u8> {
    let mut r = vec![0u8; rec::CAR_SIZE];
    r[..name.len()].copy_from_slice(name.as_bytes());
    set(&mut r, "mass", 1.3);
    set(&mut r, "aero.drag", 0.0004);
    set(&mut r, "engine.idle_rpm", 900.0);
    set(&mut r, "engine.redline_rpm", 7000.0);
    set(&mut r, "engine.max_rpm", 7600.0);
    for i in 0..9 {
        set(&mut r, &format!("engine.torque.{i}"), (0.18 + 0.02 * i as f64) * k);
    }
    set(&mut r, "gearbox.gears", 5.0);
    for g in 1..=5 {
        set(&mut r, &format!("gearbox.ratio.{g}"), 4.0 - 0.6 * g as f64);
    }
    set(&mut r, "gearbox.final_drive_rear", 3.5);
    set(&mut r, "gearbox.final_drive_front", 3.5);
    set(&mut r, "gearbox.rear_split", 1.0);
    for w in ["fl", "fr", "rr", "rl"] {
        set(&mut r, &format!("wheel.{w}.radius"), 0.32);
    }
    set(&mut r, "size.length", 4.3);
    set(&mut r, "size.width", 1.8);
    set(&mut r, "size.height", 1.3);
    r
}

fn cars() -> Vec<Vec<u8>> {
    vec![car_record("AAA", 1.0), car_record("BBB", 1.4), car_record("CCC", 1.2)]
}

fn modded(strong: f64) -> File {
    let mut f = File::new(rec::CAR);
    f.beyond_limits = true;
    for i in 0..9 {
        f.set("AAA", &format!("engine.torque.{i}"), (0.18 + 0.02 * i as f64) * strong, None).unwrap();
    }
    f
}

#[test]
fn a_launch_is_the_games_own_figures_and_a_stronger_engine_is_quicker() {
    let o = cars();
    let a = car(&o, &File::new(rec::CAR), "AAA", Version::Original).unwrap();
    let b = car(&o, &modded(1.4), "AAA", Version::Mod).unwrap();
    let l = launch(&a);
    assert_eq!(l.times, handling::launch_times(&a.kind.handling, a.kind.handling.type_index), "the loop the garage runs");
    assert!(l.samples.len() > 100);
    assert!(l.samples.windows(2).all(|w| w[1].t > w[0].t && w[1].mph >= 0.0));
    let (fa, fb) = (figures(&a), figures(&b));
    assert!(fb.peak_hp > fa.peak_hp);
    let r = rows(&fa, &fb);
    assert!(r.iter().find(|r| r.id == "peak_hp").unwrap().tone() == Tone::Better);
    assert!(what_changed(&r).iter().any(|r| r.id == "peak_hp"));
}

#[test]
fn values_beyond_the_games_range_are_held_unless_the_mod_opted_in() {
    let o = cars();
    let mut f = modded(3.0);
    f.beyond_limits = false;
    let held = car(&o, &f, "AAA", Version::Mod).unwrap();
    assert!(!held.held.is_empty());
    let opted = car(&o, &modded(3.0), "AAA", Version::Mod).unwrap();
    assert!(opted.held.is_empty());
    assert!(figures(&held).peak_hp < figures(&opted).peak_hp, "held at the game's own range");
    // Held cars never beat the strongest the game's own records have.
    let strongest = figures(&car(&o, &File::new(rec::CAR), "BBB", Version::Original).unwrap()).peak_nm;
    assert!(figures(&held).peak_nm <= strongest + 1e-6);
}

fn frames(rate_ms: &[f64], total: f64) -> Playback {
    let mut p = Playback::default();
    let (mut t, mut i) = (0.0, 0);
    while t + 1e-12 < total {
        let dt = rate_ms[i % rate_ms.len()] / 1000.0;
        let dt = dt.min(total - t);
        p.advance(dt);
        t += dt;
        i += 1;
    }
    p
}

#[test]
fn the_step_shown_depends_on_the_time_and_not_on_the_frame_rate() {
    let o = cars();
    let l = launch(&car(&o, &File::new(rec::CAR), "AAA", Version::Original).unwrap());
    for total in [0.5, 1.0, 2.5, 4.0] {
        let want = frames(&[1000.0 / 60.0], total);
        for sched in [
            vec![1000.0 / 30.0],
            vec![1000.0 / 120.0],
            vec![1000.0 / 200.0],
            // irregular: a mix of short and long frames
            vec![3.0, 17.0, 5.0, 31.0, 8.0, 12.0],
            // stalls: a quarter second now and then
            vec![4.0, 4.0, 250.0, 4.0, 700.0],
        ] {
            let p = frames(&sched, total);
            assert_eq!(p.steps(), want.steps(), "{total} s at {sched:?}");
            assert_eq!(p.shown(&l), want.shown(&l));
        }
    }
    // Run to the end, the whole launch is shown the same way.
    let p = frames(&[250.0, 3.0], 100.0);
    assert!(p.finished(&l) && p.shown(&l).len() == l.samples.len());
}

#[test]
fn two_cars_differ_by_their_rows_and_other_values() {
    let o = cars();
    let a = car(&o, &File::new(rec::CAR), "AAA", Version::Original).unwrap();
    let c = car(&o, &File::new(rec::CAR), "CCC", Version::Original).unwrap();
    let same = rows(&figures(&a), &figures(&a));
    assert!(what_changed(&same).is_empty() && other_changes(&a, &a).is_empty());
    let diff = rows(&figures(&a), &figures(&c));
    assert!(!what_changed(&diff).is_empty());
    let mut f = File::new(rec::CAR);
    f.beyond_limits = true;
    f.set("AAA", "tyre.rear.grip", 2.0, None).unwrap();
    let m = car(&o, &f, "AAA", Version::Mod).unwrap();
    assert_eq!(other_changes(&a, &m), vec![("tyres", 1)]);
    let h = hull(&a);
    assert_eq!(h.size, [4.3, 1.8, 1.3]);
}

/// An added car's launch has the copied record with its own factors, and the game's car keeps its own.
#[test]
fn an_added_car_launches_with_its_own_factors() {
    let text = "[[added]]\nname = \"OBCAR\"\ncopy_of = \"BBB\"\nzero_60_factor = 0.5\n";
    let o = crate::records::with_added_cars(rec::CAR, &cars(), Some(text));
    let added = cars::read(Some(text)).unwrap();
    let mine = File::new(rec::CAR);
    let of = |n: &str, v| figures(&car_of(&o, &mine, &added, n, v).unwrap());
    let (b, own, orig) = (of("BBB", Version::Mod), of("OBCAR", Version::Mod), of("OBCAR", Version::Original));
    let f = handling::launch_factors(1);
    assert!((own.zero_60 / b.zero_60 - f64::from(0.5 / f[0])).abs() < 1e-4, "{} {}", own.zero_60, b.zero_60);
    assert_eq!((own.zero_100, own.quarter), (b.zero_100, b.quarter));
    assert_eq!((orig.zero_60, orig.zero_100), (b.zero_60, b.zero_100), "the copy before the mod's values");
}

/// The graph's run meets the figures beside it at 60 and at 100 mph, and never turns back in time.
fn the_graph_meets_the_table(c: &Car) {
    let l = launch(c);
    for (mph, table) in [(60.0, l.times.zero_60), (100.0, l.times.zero_100)] {
        if let Some(s) = l.at_mph(mph) {
            let (at, table) = (l.seconds(s.t, s.mph), f64::from(table));
            assert!((at - table).abs() < 0.06, "{} at {mph} mph: graph {at}, table {table}", c.name);
        }
    }
    let times: Vec<f64> = l.samples.iter().map(|s| l.seconds(s.t, s.mph)).collect();
    assert!(times.windows(2).all(|w| w[1] >= w[0]), "{}", c.name);
}

#[test]
fn the_launch_graph_says_what_the_table_says() {
    let o = cars();
    for name in ["AAA", "BBB", "CCC"] {
        the_graph_meets_the_table(&car(&o, &File::new(rec::CAR), name, Version::Original).unwrap());
    }
}

mod testkit {
    #![allow(dead_code)]
    ob_testkit::bind!();
}

/// Seconds a stock car of the game takes from a standstill to 60 and to 100 mph, and over 400.5 m, driven by the
/// game's physics on a flat road at full throttle, the gearbox automatic.
fn driven(root: &std::path::Path, name: &str) -> [f64; 3] {
    use ob_sim::drive::{CarField, CarState, Controls, Input, Racer, step_cars_posting};
    let c = ob_assets::car::Car::load(root, name).unwrap();
    let w = c.car_type.wheels[0];
    let world = ob_assets::world::World::flat(4000.0);
    let mut state = CarState::new(glam::Vec3::new(-1500.0, 0.0, w.radius - w.position.z), 0.0);
    let (mut field, mut sounds) = (CarField::default(), Default::default());
    let mut step = |state: &mut CarState, throttle: f32| {
        let input = Input::Player(Controls { throttle, ..Default::default() });
        step_cars_posting(&mut [Racer { car: &c, state, input }], &mut field, &world, 1.0 / 60.0, &mut sounds);
    };
    for _ in 0..120 {
        step(&mut state, 0.0);
    }
    let start = state.position;
    let mut out = [f64::NAN; 3];
    for n in 1..60 * 60 {
        step(&mut state, 1.0);
        let t = f64::from(n) / 60.0;
        let mph = f64::from(state.speed()) * MPH;
        for (slot, done) in [mph >= 60.0, mph >= 100.0, state.position.distance(start) >= 400.5].into_iter().enumerate() {
            if done && out[slot].is_nan() {
                out[slot] = t;
            }
        }
        if out.iter().all(|t| !t.is_nan()) {
            break;
        }
    }
    out
}

/// Which times are the car's: the game's figures (the loop's times by the car's factors) are nearer to a standing start driven
/// with the game's physics than the bare loop is, so the graph takes the factors.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_figures_and_not_the_bare_loop_are_near_a_driven_car() {
    let root = testkit::game_root();
    let originals = crate::records::originals(&root, rec::CAR).unwrap();
    let (mut graph, mut bare) = ([0.0; 2], [0.0; 2]);
    for name in ["PEUGOT", "FOCUS", "COROLLA", "240SX", "MIATA"] {
        let c = car(&originals, &File::new(rec::CAR), name, Version::Original).unwrap();
        the_graph_meets_the_table(&c);
        let (l, real) = (launch(&c), driven(&root, name));
        for (k, mph) in [60.0, 100.0].into_iter().enumerate() {
            let s = l.at_mph(mph).unwrap();
            graph[k] += (l.seconds(s.t, s.mph) - real[k]).abs();
            bare[k] += (s.t - real[k]).abs();
        }
    }
    assert!(graph[0] < bare[0] && graph[1] < bare[1], "off the driven cars: graph {graph:?}, bare loop {bare:?}");
}
