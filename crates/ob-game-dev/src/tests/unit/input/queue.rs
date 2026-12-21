//! `input::queue`'s unit tests (were `crates/ob-game/src/input/queue.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_core::frame_clock::{RACE, TickClock, UNITS};
use ob_game::input::queue::*;

/// A display schedule's frame lengths (units) covering `secs`: exact
/// at `hz`, or jittered (4–40 ms, a 120 ms stall now and then).
fn schedule(hz: Option<u32>, secs: f64, seed: u64) -> Vec<i64> {
    let total = (secs * UNITS as f64) as i64;
    let mut v = Vec::new();
    let mut sum = 0;
    let mut s = seed;
    while sum < total {
        let u = match hz {
            Some(hz) => UNITS / i64::from(hz),
            None => {
                s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let r = (s >> 33) % 1000;
                if r < 4 { 120 * 36 } else { 4 * 36 + ((s >> 20) % (36 * 36)) as i64 }
            }
        };
        v.push(u);
        sum += u;
    }
    v
}

/// The tick each event (arrival times in units since boot) is applied
/// at when the window delivers it between the drawn frames of
/// `frames`: queued with [`due_tick`] at its arrival, taken at the
/// start of each tick the frames run.
fn applied_ticks(frames: &[i64], arrivals: &[i64]) -> Vec<Option<u64>> {
    let mut clock = TickClock::default();
    let mut q = InputQueue::default();
    let mut out = vec![None; arrivals.len()];
    // Delivered in arrival order.
    let mut order: Vec<usize> = (0..arrivals.len()).collect();
    order.sort_by_key(|&i| arrivals[i]);
    let (mut next_tick, mut frame_start, mut a) = (0u64, 0i64, 0usize);
    for &units in frames {
        let end = frame_start + units;
        // Events delivered before this frame starts (they arrived in
        // the previous frame's time).
        while a < order.len() && arrivals[order[a]] < end {
            let i = order[a];
            let since = arrivals[i] - frame_start;
            q.push(due_tick(next_tick, clock.acc, since, RACE), InputEvent::Wheel(i as f32));
            a += 1;
        }
        let mut f = clock.begin(units);
        while clock.tick(&mut f, RACE).is_some() {
            for e in q.take_due(next_tick) {
                let InputEvent::Wheel(i) = e else { unreachable!() };
                out[i as usize] = Some(next_tick);
            }
            next_tick += 1;
        }
        frame_start = end;
    }
    out
}

/// I1: an event arriving anywhere has its effect at the same tick at
/// 30, 60, 120 and 200 Hz: the tick whose 1/60 s window holds it.
#[test]
fn an_event_applies_at_the_same_tick_at_every_rate() {
    let period = RACE.period;
    // Arrivals all over the ticks' windows (not on a boundary, where
    // the frame and the event come at the same instant).
    let arrivals: Vec<i64> = (0..400).map(|i| period * (i / 7 + 1) + 1 + (i * 37) % (period - 2)).collect();
    let at60 = applied_ticks(&schedule(Some(60), 12.0, 0), &arrivals);
    for (i, t) in at60.iter().enumerate() {
        assert_eq!(*t, Some((arrivals[i] / period) as u64), "60 Hz, event {i}");
    }
    for hz in [30, 120, 200] {
        assert_eq!(applied_ticks(&schedule(Some(hz), 12.0, 0), &arrivals), at60, "{hz} Hz");
    }
}

/// I1 under a jittered display (4–40 ms frames, stalls): the same
/// tick, except an event in the last 2 ms of a window whose tick a
/// frame took early (the clock's snap, `SNAP_UNITS`): that tick had run
/// when it came, so it goes with the next one; and after a stall past
/// the 3-tick cap, whose dropped time has no ticks (the game slows
/// down there, as the original's 3/60 s cap makes it): tick time and
/// real time part there, so the comparison stops at the first stall.
#[test]
fn a_jittered_display_applies_events_at_their_tick() {
    let period = RACE.period;
    let arrivals: Vec<i64> = (0..3000).map(|i| period * (i / 5 + 1) + 1 + (i * 53) % (period - 2)).collect();
    for seed in [1, 2, 3] {
        let frames = schedule(None, 12.0, seed);
        // The schedule's real time against tick time: the dropped time
        // shifts every later window; compare until the first drop.
        let mut clock = TickClock::default();
        let (mut t, mut first_drop) = (0i64, i64::MAX);
        for &u in &frames {
            let mut f = clock.begin(u);
            while clock.tick(&mut f, RACE).is_some() {}
            t += u;
            if f.dropped > 0 {
                first_drop = first_drop.min(t - u);
            }
        }
        let got = applied_ticks(&frames, &arrivals);
        let mut early = 0;
        for (i, &at) in arrivals.iter().enumerate().filter(|(_, at)| **at < first_drop) {
            let want = (at / period) as u64;
            let g = got[i].expect("applied");
            if g != want {
                assert!(
                    g == want + 1 && at % period >= period - ob_core::frame_clock::SNAP_UNITS,
                    "seed {seed}, event at {at}: tick {g}, want {want}"
                );
                early += 1;
            }
        }
        assert!(early * 50 < arrivals.len(), "seed {seed}: {early} snapped");
    }
}

/// Several events in one frame keep their order; at 200 Hz a frame
/// without a tick keeps them for the next one.
#[test]
fn order_is_kept_and_events_wait_for_a_tick() {
    let mut q = InputQueue::default();
    q.push(3, InputEvent::press(KeyCode::ArrowDown));
    q.push(3, InputEvent::KeyUp(KeyCode::ArrowDown));
    q.push(4, InputEvent::press(KeyCode::Enter));
    q.push(3, InputEvent::Button(true));
    assert!(q.take_due(2).is_empty());
    assert_eq!(
        q.take_due(3),
        vec![InputEvent::press(KeyCode::ArrowDown), InputEvent::KeyUp(KeyCode::ArrowDown), InputEvent::Button(true)]
    );
    assert_eq!(q.len(), 1);
    // A tick that came late (the harness named a tick already run).
    assert_eq!(q.take_due(9), vec![InputEvent::press(KeyCode::Enter)]);
    // 200 Hz: 180 units a frame, a tick every 600: a frame without a
    // tick leaves the event for the next tick.
    let mut clock = TickClock::default();
    let mut f = clock.begin(180);
    assert!(clock.tick(&mut f, RACE).is_none());
    assert_eq!(due_tick(0, clock.acc, 50, RACE), 0);
}

/// A click acts at the point it arrived at, though the cursor moved on
/// before the tick; hover then sees the newest point on the next tick.
#[test]
fn a_click_hits_where_it_arrived() {
    use crate::input::mouse::{MouseState, apply_mouse, sample_mouse};
    let (a, b, c) = (Vec2::new(100.0, 50.0), Vec2::new(300.0, 200.0), Vec2::new(310.0, 205.0));
    let mut m = ob_menus::frontend::mouse::Mouse::default();
    let mut st = MouseState::default();
    for e in [
        InputEvent::CursorMoved(a),
        InputEvent::Button(true),
        InputEvent::CursorMoved(b),
        InputEvent::Button(false),
        InputEvent::CursorMoved(c),
    ] {
        apply_mouse(&mut m, &mut st, &e, 0.0);
    }
    let tick = sample_mouse(&mut m, &mut st);
    assert_eq!(tick.at, Some(a));
    assert!(tick.pressed && tick.released);
    // The next tick: a move from the click's point to the newest.
    let next = sample_mouse(&mut m, &mut st);
    assert_eq!(next.at, Some(c));
    assert!(next.moved() && !next.pressed);
    // Moves alone coalesce to the newest point.
    apply_mouse(&mut m, &mut st, &InputEvent::CursorMoved(a), 0.0);
    apply_mouse(&mut m, &mut st, &InputEvent::CursorMoved(b), 0.0);
    assert_eq!(sample_mouse(&mut m, &mut st).at, Some(b));
}

/// I2: the scroll arrows' repeat gate on the real-time clock fires on
/// the same ticks at every display rate (a press each tick: one arrow
/// step every 4th RACE tick, 0x538216).
#[test]
fn arrow_repeat_fires_on_the_same_ticks_at_every_rate() {
    use crate::input::mouse::arrow_gate_open;
    let fired = |frames: &[i64]| {
        let mut clock = TickClock::default();
        let mut game = ob_core::game_clock::GameClock::default();
        let (mut last, mut out) = (None, Vec::new());
        for &u in frames {
            let mut f = clock.begin(u);
            while let Some(dt) = clock.tick(&mut f, RACE) {
                game.begin();
                if arrow_gate_open(game.real, last) {
                    last = Some(game.real);
                    out.push(game.tick);
                }
                game.tick(dt, true, false);
            }
        }
        out.truncate(100);
        out
    };
    let at60 = fired(&schedule(Some(60), 8.0, 0));
    assert_eq!(&at60[..4], &[0, 4, 8, 12]);
    for hz in [30, 120, 200] {
        assert_eq!(fired(&schedule(Some(hz), 8.0, 0)), at60, "{hz} Hz");
    }
}

/// Report #349: the time from a key's arrival to the start of the
/// drawn frame that runs its tick (the car sees it there), at 60, 170
/// and 200 frames per second: never more than the rest of its tick's
/// 1/60 s window plus one frame, about half a tick plus half a frame
/// on average; no event is dropped, and a press and its release in one
/// tick both reach it (`order_is_kept_and_events_wait_for_a_tick`).
/// Prints the means (ms) and the drawn frames in between.
#[test]
fn input_reaches_its_tick_within_a_frame_of_its_window() {
    let period = RACE.period;
    let arrivals: Vec<i64> = (0..2000).map(|i| period * (i / 9 + 1) + 1 + (i * 61) % (period - 2)).collect();
    for hz in [60, 170, 200] {
        let frames = schedule(Some(hz), 40.0, 0);
        let frame = UNITS / i64::from(hz);
        let ticks = applied_ticks(&frames, &arrivals);
        // When each tick runs: the start of the frame that runs it.
        let mut clock = TickClock::default();
        let (mut run_at, mut t) = (Vec::new(), 0i64);
        for &u in &frames {
            t += u;
            let mut f = clock.begin(u);
            while clock.tick(&mut f, RACE).is_some() {
                run_at.push(t);
            }
        }
        let (mut sum, mut worst, mut frames_between) = (0i64, 0i64, 0i64);
        for (i, tick) in ticks.iter().enumerate() {
            let tick = tick.expect("every event reaches a tick") as usize;
            let wait = run_at[tick] - arrivals[i];
            let window_end = (arrivals[i] / period + 1) * period;
            assert!(wait > 0 && run_at[tick] - window_end <= frame + 1, "{hz} fps, event {i}: {wait} units");
            sum += wait;
            worst = worst.max(wait);
            frames_between += (wait + frame - 1) / frame;
        }
        let n = arrivals.len() as f64;
        let ms = |u: f64| u * 1000.0 / UNITS as f64;
        eprintln!(
            "{hz} fps: arrival -> its tick runs {:.1} ms mean, {:.1} ms worst, {:.2} drawn frames in between",
            ms(sum as f64 / n),
            ms(worst as f64),
            frames_between as f64 / n
        );
        assert!(ms(sum as f64 / n) < ms((period / 2 + frame) as f64) + 0.5, "{hz} fps");
    }
}

/// A long frame: an event past the cap's ticks goes with the next
/// frame's first tick (the stall's time beyond the cap is dropped).
#[test]
fn a_stall_puts_late_events_on_the_next_frames_first_tick() {
    assert_eq!(due_tick(10, 0, 5 * RACE.period + 3, RACE), 13);
    assert_eq!(due_tick(10, 0, 3 * RACE.period - 3, RACE), 12);
    assert_eq!(due_tick(10, -72, 10, RACE), 10);
    assert_eq!(due_tick(10, 0, RACE.period, RACE), 11);
}
