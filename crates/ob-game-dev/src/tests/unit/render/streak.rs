//! `render::streak`'s unit tests (were `crates/ob-game/src/render/streak.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::render::streak::*;
use ob_render::render::postfx::StreakFrame;

fn commits(f: StreakFrame) -> (u32, bool) {
    (f.commits, f.scratch)
}

/// One tick a frame (60 Hz, either α convention): one commit each,
/// as the per-frame path.
#[test]
fn one_tick_a_frame_commits_once() {
    let mut s = StreakTicks::default();
    for t in 1..100 {
        assert_eq!(commits(s.frame(t, 1, 0.0, false, true)), (1, false));
    }
    let mut s = StreakTicks::default();
    for t in 1..100 {
        assert_eq!(commits(s.frame(t, 1, 1.0, false, true)), (1, false));
    }
}

/// No new tick: nothing committed; between ticks the scratch.
#[test]
fn no_tick_commits_nothing() {
    let mut s = StreakTicks::default();
    assert_eq!(commits(s.frame(5, 1, 0.0, false, true)), (1, false));
    assert_eq!(commits(s.frame(5, 0, 0.0, false, true)), (0, false));
    assert_eq!(commits(s.frame(5, 0, 0.5, false, true)), (0, true));
    assert_eq!(commits(s.frame(5, 0, 1.0, false, true)), (0, false));
}

/// 30 Hz: the probe between the frame's ticks commits the first slot,
/// the frame the second; a 200 Hz frame between ticks after its probe
/// commits nothing and shows the scratch.
#[test]
fn probes_take_the_slots_frames_do_not_stand_on() {
    let mut s = StreakTicks::default();
    assert_eq!(commits(s.frame(1, 1, 0.0, false, true)), (1, false));
    for k in 1..50u64 {
        assert_eq!(commits(s.frame(2 * k, 0, 0.0, true, true)), (1, false), "probe {k}");
        assert_eq!(commits(s.frame(2 * k + 1, 2, 0.0, false, true)), (1, false), "frame {k}");
    }
    assert_eq!(commits(s.frame(200, 0, 0.0, true, true)), (1, false));
    assert_eq!(commits(s.frame(200, 1, 0.3, false, true)), (0, true));
    // A probe of a slot already committed does nothing.
    assert_eq!(commits(s.frame(200, 0, 0.0, true, true)), (0, false));
}

/// Without probes (cheap form): the ticks a frame took, at most 3;
/// ticks without a drawn frame (the harness's warm-ups) are not made up.
#[test]
fn without_probes_a_frame_commits_its_ticks() {
    let mut s = StreakTicks::default();
    assert_eq!(commits(s.frame(1, 1, 0.0, false, false)), (1, false));
    assert_eq!(commits(s.frame(3, 2, 0.0, false, false)), (2, false));
    assert_eq!(commits(s.frame(6, 3, 0.5, false, false)), (3, false), "shows its commits");
    assert_eq!(commits(s.frame(6, 0, 0.7, false, false)), (0, true), "the scratch without a tick");
    assert_eq!(commits(s.frame(40, 1, 0.0, false, false)), (1, false));
}

/// A machine whose scene render costs `render` s (GPU), the display
/// held to `target` s (vsync; None: uncapped, no vsync), run
/// for `secs` s of frames; `gpu`: timestamp queries there. The frames'
/// length follows the form: exact mode draws a probe for each tick
/// in the frame (the rates where frames do not land on ticks).
/// -> (exact at the end, form changes, share of time in exact mode).
fn run(render: f32, target: Option<f32>, secs: f32, gpu: bool, stall_at: Option<f32>) -> (bool, u32, f32) {
    let t = 1.0 / 60.0;
    let mut g = Governor::default();
    let (mut clock, mut acc, mut probes, mut changes, mut exact_time) = (0.0f32, 0.0f32, 0u32, 0u32, 0.0f32);
    let mut stalled = false;
    while clock < secs {
        let renders = 1 + probes;
        // Held to the refresh (a missed one waits for the next).
        let work = render * renders as f32 + 0.0002;
        let mut interval = target.map_or(work, |p| (work / p).ceil() * p);
        if let Some(at) = stall_at.filter(|&at| clock >= at && !stalled) {
            let _ = at;
            stalled = true;
            interval = 0.5;
        }
        let was = g.exact;
        let probing = g.frame_probes(interval, t);
        g.sample(FrameSample {
            interval,
            renders,
            cpu: 0.0002 * renders as f32,
            gpu: gpu.then_some(render),
            target,
            tick_period: t,
            display: target,
        });
        if g.exact != was {
            changes += 1;
        }
        if g.exact {
            exact_time += interval;
        }
        acc += interval;
        let ticks = (acc / t).floor();
        acc -= ticks * t;
        probes = if probing && g.exact { (ticks as u32).min(3) } else { 0 };
        clock += interval;
    }
    (g.exact, changes, exact_time / clock)
}

/// Uncapped and GPU-bound at 40 / 75 / 140 fps: probes would take a
/// large share of the machine, so the cheap form, entered once and kept.
#[test]
fn gpu_bound_without_vsync_goes_cheap() {
    for fps in [40.0f32, 75.0, 140.0] {
        for gpu in [true, false] {
            let (exact, changes, _) = run(1.0 / fps, None, 60.0, gpu, None);
            assert!(!exact, "{fps} fps (timestamps {gpu}): cheap");
            assert_eq!(changes, 1, "{fps} fps (timestamps {gpu}): one change");
        }
    }
}

/// Vsync at 60 Hz with frames missed (a render over the refresh): cheap.
#[test]
fn vsync_missing_frames_goes_cheap() {
    for gpu in [true, false] {
        let (exact, changes, _) = run(0.018, Some(1.0 / 60.0), 60.0, gpu, None);
        assert!(!exact && changes == 1, "timestamps {gpu}");
    }
}

/// Lots of headroom: a 50 Hz display, a 30 fps cap, 144 and 200 Hz, and
/// uncapped on a fast machine (0.7 ms and 2.5 ms a render): exact, never
/// left.
#[test]
fn headroom_stays_exact() {
    for (render, target) in [
        (0.002, Some(1.0 / 50.0)),
        (0.002, Some(1.0 / 30.0)),
        (0.001, Some(1.0 / 144.0)),
        (0.001, Some(1.0 / 200.0)),
        (0.0007, None),
        (0.0025, None),
    ] {
        let (exact, changes, share) = run(render, target, 60.0, true, None);
        assert!(exact && changes == 0 && share == 1.0, "{render} s a render, target {target:?}");
    }
}

/// One long frame (a 0.5 s stall) does not change the form, and that
/// frame draws no probes (its ticks are committed by the frame itself).
#[test]
fn a_stall_does_not_flip_the_form() {
    let (exact, changes, _) = run(0.001, Some(1.0 / 144.0), 20.0, true, Some(5.0));
    assert!(exact && changes == 0);
    let g = Governor::default();
    assert!(!g.frame_probes(0.5, 1.0 / 60.0), "no burst of probes after a hitch");
    assert!(g.frame_probes(1.0 / 30.0, 1.0 / 60.0), "a steady 30 Hz frame probes its first tick");
    assert!(g.frame_probes(1.0 / 144.0, 1.0 / 60.0));
}

/// The thresholds' gap and the dwells keep a borderline machine from
/// flapping: a render cost that puts the load between LEAVE and ENTER
/// keeps whatever form it is in; one just over ENTER switches once
/// (uncapped: the frames' length follows the work).
#[test]
fn borderline_does_not_flap() {
    let t = 1.0f32 / 60.0;
    for render in [0.20 * t, 0.27 * t] {
        let (exact, changes, _) = run(render, None, 120.0, true, None);
        assert!(exact && changes == 0, "{render}");
    }
    let (exact, changes, _) = run(0.32 * t, None, 120.0, true, None);
    assert!(!exact && changes == 1);
}

/// Back to exact when the load drops (a menu, a lighter scene), after
/// the cheap form's dwell, which doubles when exact did not hold.
#[test]
fn returns_to_exact_and_backs_off() {
    let t = 1.0f32 / 60.0;
    let mut g = Governor::default();
    // Frames until the form changes: s taken.
    let until_change = |g: &mut Governor, render: f32| {
        let (was, mut c) = (g.exact, 0.0f32);
        while g.exact == was && c < 100.0 {
            g.sample(FrameSample {
                interval: 1.0 / 144.0,
                renders: 1,
                cpu: 0.0002,
                gpu: Some(render),
                target: Some(1.0 / 144.0),
                tick_period: t,
                display: Some(1.0 / 144.0),
            });
            c += 1.0 / 144.0;
        }
        c
    };
    assert!(until_change(&mut g, 0.006) < 2.0);
    assert!(!g.exact);
    let first = until_change(&mut g, 0.001);
    assert!(g.exact && (Governor::MIN_CHEAP..Governor::MIN_CHEAP + 1.0).contains(&first), "{first}");
    assert!(until_change(&mut g, 0.006) < 2.0);
    let second = until_change(&mut g, 0.001);
    assert!(g.exact && second >= 2.0 * Governor::MIN_CHEAP, "{second}: the dwell doubled");
}

/// A window run: `frame(k, clock, renders)` gives frame k's sample
/// (its interval, CPU, GPU, target) for a frame with `renders` scene
/// renders; the probes follow the form and the ticks as in the window
/// (a frame spanning n ticks probes n − 1 of them, one between ticks
/// the tick before it; α within 2 % of a tick snaps to it).
/// -> (exact at the end, form changes, share of time exact, probes).
fn window_run(secs: f32, mut frame: impl FnMut(u64, f32, u32) -> FrameSample) -> (bool, u32, f32, u64) {
    let mut g = Governor::default();
    let (mut clock, mut acc, mut changes, mut exact_time, mut probes, mut total) =
        (0.0f32, 0.0f64, 0u32, 0.0f32, 0u32, 0u64);
    let mut k = 0u64;
    while clock < secs {
        let s = frame(k, clock, 1 + probes);
        let t = s.tick_period;
        let was = g.exact;
        let probing = g.frame_probes(s.interval, t);
        g.sample(s);
        changes += u32::from(g.exact != was);
        if g.exact {
            exact_time += s.interval;
        }
        acc += f64::from(s.interval / t);
        let mut ticks = acc.floor();
        acc -= ticks;
        if acc > 0.98 {
            ticks += 1.0;
            acc = 0.0;
        }
        let between = acc > 0.02;
        let ticks = (ticks as u32).min(3);
        probes = if probing && g.exact && ticks > 0 { ticks - 1 + u32::from(between) } else { 0 };
        total += u64::from(probes);
        clock += s.interval;
        k += 1;
    }
    (g.exact, changes, exact_time / clock, total)
}

/// The free-roam failure seen in a window: a machine whose scene render
/// costs about a millisecond, uncapped (mailbox: no target), with a
/// hitch every hundredth frame (streaming, a busy machine's scheduling:
/// 30 ms of interval and of the frame's own work) and, first, a frame
/// with a load in it (0.9 s of work in a frame that began 0.2 ms after
/// the one before). Time-weighted, the hitches made the cost several
/// times the typical render's (the cheap form at 700 fps); the load
/// frame's work passed the stall filter, which looked only at the
/// interval. The typical render decides: exact, never left, with and
/// without timestamps.
#[test]
fn hitches_and_a_load_do_not_make_a_fast_machine_cheap() {
    // (interval, CPU, GPU) of a typical frame: 700 fps on the
    // developer's machine, the private Xvfb window's 2.75 ms.
    for (interval, cpu, gpu) in [(0.00143f32, 0.0003f32, 0.0006f32), (0.00275, 0.0008, 0.0017)] {
        for timestamps in [true, false] {
            let r = window_run(60.0, |k, _, renders| {
                let probe = 0.7 * gpu.max(cpu) * (renders - 1) as f32;
                let (interval, cpu) = match k {
                    0 => (0.0002, 0.9),
                    _ if k % 100 == 50 => (0.03, 0.03),
                    _ => (interval + probe, cpu * renders as f32),
                };
                FrameSample {
                    interval,
                    renders,
                    cpu,
                    gpu: timestamps.then_some(gpu),
                    target: None,
                    tick_period: 1.0 / 60.0,
                    display: None,
                }
            });
            let (exact, changes, share, _) = r;
            assert!(exact && changes == 0 && share == 1.0, "{interval} s frames, timestamps {timestamps}: {r:?}");
        }
    }
}

/// Vsync at exactly 60 and 120 Hz (the 120 Hz frames alternate on a
/// tick and half way, the 60 Hz ones land on ticks, a little jitter):
/// no probe is needed and none is drawn, and the form never changes,
/// cheap render or expensive (a 60 Hz machine using 13 ms of each
/// 16.7 ms frame goes cheap once, then stays).
#[test]
fn vsync_at_the_tick_rate_and_twice_it_needs_no_probes_and_does_not_flap() {
    for hz in [60.0f32, 120.0] {
        for (gpu, cheap) in [(0.001f32, false), (0.004, false), (0.013, true)] {
            if hz == 120.0 && gpu > 1.0 / 120.0 {
                continue;
            }
            let r = window_run(60.0, |k, _, renders| FrameSample {
                interval: 1.0 / hz + [0.0002, -0.0002, 0.0001, -0.0001][k as usize % 4],
                renders,
                cpu: 0.0005,
                gpu: Some(gpu),
                target: Some(1.0 / hz),
                tick_period: 1.0 / 60.0,
                display: Some(1.0 / hz),
            });
            let (exact, changes, _, probes) = r;
            assert_eq!(probes, 0, "{hz} Hz, {gpu} s a render: {r:?}");
            assert!(exact != cheap && changes == u32::from(cheap), "{hz} Hz, {gpu} s a render: {r:?}");
        }
    }
}

/// A 50 Hz display and a frame cap of 30 with headroom (2 ms a render):
/// exact, with its probes, through hitches.
#[test]
fn fifty_hertz_and_a_thirty_cap_stay_exact() {
    for hz in [50.0f32, 30.0] {
        let r = window_run(60.0, |k, _, renders| FrameSample {
            interval: if k % 100 == 50 { 0.05 } else { 1.0 / hz },
            renders,
            cpu: 0.0005 * renders as f32,
            gpu: Some(0.002),
            target: Some(1.0 / hz),
            tick_period: 1.0 / 60.0,
            display: Some(1.0 / hz),
        });
        let (exact, changes, share, probes) = r;
        assert!(exact && changes == 0 && share == 1.0 && probes > 0, "{hz}: {r:?}");
    }
}

/// A starved machine (uncapped, 30 ms a render, every frame) leaves the
/// exact form within a second of the start, and within a second of the
/// load arriving after a light start.
#[test]
fn a_starved_machine_goes_cheap_within_a_second() {
    let starved = |from: f32| {
        let mut changed_at = None;
        let mut g = Governor::default();
        let mut clock = 0.0f32;
        while clock < from + 5.0 {
            let render: f32 = if clock < from { 0.001 } else { 0.03 };
            g.sample(FrameSample {
                interval: render.max(0.004),
                renders: 1,
                cpu: 0.0005,
                gpu: Some(render),
                target: None,
                tick_period: 1.0 / 60.0,
                display: None,
            });
            clock += render.max(0.004);
            if !g.exact && changed_at.is_none() {
                changed_at = Some(clock);
            }
        }
        changed_at.map(|t| t - from)
    };
    for from in [0.0f32, 5.0] {
        let after = starved(from).expect("cheap");
        assert!(after <= 1.0, "load from {from} s: cheap {after} s after");
    }
}

/// A small GPU whose frames already fill most of each refresh: a
/// 144 Hz display (vsync, and mailbox: frames back to back with the
/// refresh known), 4.6–5.0 ms a scene render, measured on an integrated
/// GPU at 1366 × 768 Original (free roam; the race start's 7.1–7.8 ms
/// against a 30 Hz tick). The probes alone are 21–30 % of the tick, under
/// ENTER; with the frames' 66–112 % of each refresh the machine is
/// full: cheap within a second, kept. The same renders with the display
/// unknown (uncapped) decide as before (exact), and a strong GPU at
/// 144 Hz (1 ms a render) stays exact.
#[test]
fn frames_filling_the_refresh_go_cheap() {
    let p = 1.0f32 / 144.0;
    for (render, tick) in [(0.0046f32, 1.0f32 / 60.0), (0.005, 1.0 / 60.0), (0.0074, 1.0 / 30.0)] {
        for vsync in [true, false] {
            let r = window_run(30.0, |_, _, renders| {
                let work = render * renders as f32 + 0.0002;
                let interval = if vsync { (work / p).ceil() * p } else { work };
                FrameSample {
                    interval,
                    renders,
                    cpu: 0.0003 * renders as f32,
                    gpu: Some(render),
                    target: vsync.then_some(p),
                    tick_period: tick,
                    display: Some(p),
                }
            });
            let (exact, changes, share, _) = r;
            assert!(!exact && changes == 1, "{render} s a render, vsync {vsync}: {r:?}");
            assert!(share * 30.0 <= 1.5, "{render} s a render, vsync {vsync}: cheap after {} s", share * 30.0);
            let g = Governor { cost: Some(render), ..Default::default() };
            assert!(g.load(tick) < Governor::ENTER, "the probes alone are under the threshold");
        }
        // Uncapped with the refresh unknown: the probe load alone, as before.
        let r = window_run(30.0, |_, _, renders| FrameSample {
            interval: render * renders as f32 + 0.0002,
            renders,
            cpu: 0.0003 * renders as f32,
            gpu: Some(render),
            target: None,
            tick_period: tick,
            display: None,
        });
        assert!(r.0 && r.1 == 0, "{render} s a render, display unknown: {r:?}");
    }
    // A strong GPU at 144 Hz (1 ms; 4K Original's 2.3 ms): exact, never left.
    for render in [0.001f32, 0.0023] {
        let r = window_run(30.0, |_, _, renders| FrameSample {
            interval: p,
            renders,
            cpu: 0.0003 * renders as f32,
            gpu: Some(render),
            target: Some(p),
            tick_period: 1.0 / 60.0,
            display: Some(p),
        });
        assert!(r.0 && r.1 == 0 && r.2 == 1.0, "{render} s a render at 144 Hz: {r:?}");
    }
}

/// The knob's forced form wins over the measurements.
#[test]
fn forced_form_wins() {
    let mut g = Governor { forced: Some(true), ..Default::default() };
    for _ in 0..1000 {
        g.sample(FrameSample {
            interval: 0.03,
            renders: 2,
            cpu: 0.03,
            gpu: Some(0.015),
            target: None,
            tick_period: 1.0 / 60.0,
            display: None,
        });
    }
    assert!(g.exact);
    g.forced = Some(false);
    g.sample(FrameSample {
        interval: 0.001,
        renders: 1,
        cpu: 0.0,
        gpu: Some(0.0001),
        target: None,
        tick_period: 1.0 / 60.0,
        display: None,
    });
    assert!(!g.exact);
}
