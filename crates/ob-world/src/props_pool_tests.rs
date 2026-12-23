//! The knock-over props' pool and clean-up over a long crash session (#1081, `ob_sim::smackable` "pool"):
//! free roam on L4RA, the player put before prop after prop across the city and driven into it. The pool never holds
//! more than 32 props, it fills to where the original's clean-up deletes far props, a deleted prop never wakes again,
//! and every frame rate gives the same session tick for tick.
use crate::World;
use crate::world_loop::{Presses, RecordedTick};
use glam::{Vec2, Vec3};
use ob_core::frame_clock::TickClock;
use ob_sim::drive::Controls;
use ob_sim::smackable::POOL_SLOTS;

/// Props at least 150 m apart (in placement order), each with the way in along its own x axis.
fn targets(w: &World) -> Vec<(Vec3, Vec3)> {
    let mut out: Vec<(Vec3, Vec3)> = Vec::new();
    for p in &w.drive.world.smackables {
        let at = p.rest.w_axis.truncate();
        if out.iter().all(|(q, _)| q.truncate().distance(at.truncate()) > 150.0) {
            let x = p.rest.x_axis.truncate();
            out.push((at, Vec2::new(x.x, x.y).normalize_or(Vec2::X).extend(0.0)));
        }
    }
    out
}

/// Per tick: the props awake, deleted for good, and which props are awake (a bit set's hash).
type Row = (usize, usize, u64);

fn session(fps: u32, stops: usize) -> Vec<Row> {
    let mut w = crate::tests::world(7);
    let goals = targets(&w);
    assert!(goals.len() >= stops, "{} spread props", goals.len());
    let mut clock = TickClock::default();
    let mut rows = Vec::new();
    let mut n = 0usize;
    let per_stop = 150;
    let controls = Controls { throttle: 1.0, ..Default::default() };
    'frames: loop {
        let units = clock.units_of_secs(1.0 / fps as f32);
        let mut frame = clock.begin(units);
        while let Some(dt) = clock.tick(&mut frame, w.tick_rate()) {
            if n % per_stop == 0 {
                let (at, dir) = goals[n / per_stop];
                let start = at - dir * 12.0;
                let z = w.drive.world.road_height_below(start + Vec3::Z * 3.0).unwrap_or(start.z) + 0.6;
                w.drive.place_reset(Vec3::new(start.x, start.y, z), dir.y.atan2(dir.x));
                w.drive.state.velocity = dir * 22.0;
            }
            w.replay_tick(&RecordedTick { dt, controls, held: 0, presses: Presses::default() }, None, 0);
            let p = &w.drive.props;
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for k in 0..w.drive.world.smackables.len() {
                if p.is_awake(k) {
                    h = (h ^ k as u64).wrapping_mul(0x100_0000_01b3);
                }
                if p.is_removed(k) {
                    assert!(!p.is_awake(k), "tick {n}: prop {k} was deleted for good and woke again");
                }
            }
            rows.push((p.awake(), p.removed(), h));
            n += 1;
            if n == stops * per_stop {
                break 'frames;
            }
        }
    }
    rows
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_long_crash_session_keeps_the_pool_and_cleans_up_at_every_rate() {
    crate::testkit::game();
    let stops = 70;
    let base = session(60, stops);
    let most = base.iter().map(|r| r.0).max().unwrap();
    let removed = base.last().unwrap().1;
    eprintln!("most awake {most}, removed {removed}, at the end awake {}", base.last().unwrap().0);
    assert!(most <= POOL_SLOTS, "never more than the pool's 32 slots");
    assert!(most > POOL_SLOTS - 10, "the session fills the pool past the clean-up's mark: {most}");
    assert!(removed > 0, "the clean-up deleted far props");
    for fps in [30, 120, 200] {
        let other = session(fps, stops);
        let first = base.iter().zip(&other).position(|(a, b)| a != b);
        assert_eq!(first.map(|t| (t, base[t], other[t])), None, "{fps} fps: the first tick that differs from 60 fps");
    }
}
