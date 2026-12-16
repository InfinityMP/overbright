//! Keyboard Steering (docs/playing/controller-support.md): the opt-in ramp
//! on the digital steer. The original turns a held steer key into full lock
//! at once (0x571CD0 → 0x407750, ±1); with the extra on, the value the
//! driving input hands over moves toward ±1 at most `1 / t_up` per second
//! and back to 0 at `1 / t_down`. It advances once per world tick (the
//! fixed 1/60 s), never per drawn frame, so the sequence is the same at any
//! frame rate. The native steering path (response curve, lock, rate limit,
//! the running means) is untouched and reads the ramped value.

/// The ramped digital steer, −1 (left) .. 1 (right) as `Controls::steer`.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SteerRamp {
    pub value: f32,
}

fn toward(v: f32, goal: f32, step: f32) -> f32 {
    if v < goal { (v + step).min(goal) } else { (v - step).max(goal) }
}

impl SteerRamp {
    /// One tick of `dt` seconds with the digital steer `target` (−1, 0 or 1:
    /// 0 when no key, or both, are held). A reversal crosses 0 at the up
    /// rate. Returns the ramped steer.
    pub fn step(&mut self, target: f32, times: (f32, f32), dt: f32) -> f32 {
        let (t_up, t_down) = times;
        self.value = if target == 0.0 { toward(self.value, 0.0, dt / t_down) } else { toward(self.value, target, dt / t_up) };
        self.value
    }

    /// The stick or wheel steers: the ramp rests at 0.
    pub fn reset(&mut self) {
        self.value = 0.0;
    }
}

/// The digital steer of the held actions as `Controls::steer` (−1 left,
/// 1 right), 0 when neither or both are held (0x571CD0: both fall back to
/// the stick).
pub fn digital_target(held: u64) -> f32 {
    use super::act;
    let h = |a: u8| held & (1u64 << a) != 0;
    match (h(act::STEER_LEFT), h(act::STEER_RIGHT)) {
        (true, false) => -1.0,
        (false, true) => 1.0,
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMOOTH: (f32, f32) = (0.12, 0.08);
    const SMOOTHER: (f32, f32) = (0.25, 0.15);

    /// Runs `ticks` world ticks of 1/60 s with `target`.
    fn run(r: &mut SteerRamp, target: f32, times: (f32, f32), ticks: usize) -> Vec<f32> {
        (0..ticks).map(|_| r.step(target, times, 1.0 / 60.0)).collect()
    }

    #[test]
    fn reaches_full_lock_within_t_up_then_releases_within_t_down() {
        for (times, up, down) in [(SMOOTH, 8, 5), (SMOOTHER, 15, 9)] {
            let mut r = SteerRamp::default();
            let a = run(&mut r, 1.0, times, up + 1);
            assert_eq!(*a.last().unwrap(), 1.0, "{times:?}");
            assert!(a[up - 2] < 1.0);
            let b = run(&mut r, 0.0, times, down + 1);
            assert_eq!(*b.last().unwrap(), 0.0, "{times:?}");
        }
    }

    #[test]
    fn a_tap_gives_partial_lock() {
        let mut r = SteerRamp::default();
        let tap = run(&mut r, -1.0, SMOOTHER, 3);
        let peak = tap.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.1 && peak < 0.5, "{peak}");
        let after = run(&mut r, 0.0, SMOOTHER, 20);
        assert_eq!(*after.last().unwrap(), 0.0);
        assert!(after.iter().all(|v| *v <= 0.0), "no overshoot to the other side");
    }

    #[test]
    fn a_reversal_crosses_zero_at_the_up_rate() {
        let mut r = SteerRamp { value: 1.0 };
        let v = run(&mut r, -1.0, SMOOTH, 4);
        // 1/60 / 0.12 per tick = 0.1389.
        assert!((v[0] - (1.0 - 1.0 / 7.2)).abs() < 1e-5);
        assert!(v.windows(2).all(|w| w[1] < w[0]));
    }

    #[test]
    fn the_sequence_is_the_same_at_every_frame_rate() {
        // The ramp runs on world ticks: a rendered frame holds 0, 1 or 2
        // ticks, so the value after N ticks does not depend on the frame
        // rate (the game-level test drives real frames at 30 to 200 fps,
        // tests/kb_steer.rs). Here: the same N ticks in any grouping.
        let mut a = SteerRamp::default();
        let reference = run(&mut a, 1.0, SMOOTHER, 60);
        for per_frame in [1usize, 2, 3] {
            let mut r = SteerRamp::default();
            let mut seen = Vec::new();
            while seen.len() < 60 {
                for _ in 0..per_frame.min(60 - seen.len()) {
                    seen.push(r.step(1.0, SMOOTHER, 1.0 / 60.0));
                }
            }
            assert_eq!(seen, reference);
        }
    }

    #[test]
    fn target_of_the_held_actions() {
        use super::super::act;
        assert_eq!(digital_target(0), 0.0);
        assert_eq!(digital_target(1 << act::STEER_LEFT), -1.0);
        assert_eq!(digital_target(1 << act::STEER_RIGHT), 1.0);
        assert_eq!(digital_target((1 << act::STEER_LEFT) | (1 << act::STEER_RIGHT)), 0.0);
    }
}
