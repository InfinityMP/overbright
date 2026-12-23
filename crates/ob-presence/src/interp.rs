//! Smooth movement of a remote car between its updates.
//!
//! A feed delivers a remote car's state about 20 times a second, with network jitter, gaps and the odd reordered
//! or repeated update. [`Interpolator`] shows the car a little in the past, between two updates it really has
//! (Hermite curve on the positions and velocities, so the speed is continuous), with a small *adaptive* delay: it
//! follows the measured spacing and jitter of the updates and slews slowly, so a better network gives a shorter
//! delay and a bad one a longer one without the car stretching visibly. Only when no newer update has come does it
//! extrapolate, and only for [`EXTRAPOLATE_MAX_S`], easing to a stop. When the updates go on after such a stall the car
//! drives the road it missed, faster than it was driven by at most [`CATCH_UP_MAX`], until it is where it belongs; it
//! neither rushes there in a few frames nor jumps. A teleport, a reset or a change of the sender's epoch, and a stall of
//! more than [`LAG_MAX_S`], is a *snap*: the car is shown at the new place at once.
//!
//! Pure data in, data out: no clock of its own (the caller passes seconds on any steady clock), no game types.
//! It never touches the local car or the simulation; only what a car is *drawn* as passes through it.

use crate::PoseSample;
use std::collections::VecDeque;

/// Extrapolation stops after this long past the newest update (the car eases to a halt over it, so it goes on for half
/// as long at its speed).
pub const EXTRAPOLATE_MAX_S: f32 = 0.3;
/// After a stall the drawn time runs up to this much faster than the clock (a share of it), slower the closer it comes.
pub const CATCH_UP_MAX: f64 = 0.8;
const CATCH_UP_MIN: f64 = 0.15;
/// The share per second of lag.
const CATCH_UP_GAIN: f64 = 1.5;
/// How much the drawn time may differ from the clock's pace on a steady link (the delay's and the offset's slewing).
const SLEW: f64 = DELAY_RISE_RATE + OFFSET_RATE + 0.01;
/// Farther behind than this the missed road is not driven any more.
pub const LAG_MAX_S: f64 = 2.0;
/// The shortest and longest delay the car is shown behind its newest update.
pub const DELAY_MIN_S: f64 = 0.07;
pub const DELAY_MAX_S: f64 = 0.35;
/// How fast the delay may change (seconds of delay per second): a rise is faster than a fall.
const DELAY_RISE_RATE: f64 = 0.10;
const DELAY_FALL_RATE: f64 = 0.02;
/// How fast the clock offset may follow its estimate.
const OFFSET_RATE: f64 = 0.05;
/// A move faster than this over more than [`TELEPORT_MIN_M`] between two updates is a teleport (metres per second).
const TELEPORT_SPEED: f64 = 250.0;
const TELEPORT_MIN_M: f32 = 20.0;
/// An error a continuity blend would have to hide that is bigger than this is a snap instead (metres).
const BLEND_MAX_M: f32 = 8.0;
/// How quickly a small jump (an update that disagrees with the extrapolation) is blended away (seconds).
const BLEND_TAU_S: f32 = 0.08;
/// A sender clock that goes back by more than this has restarted (seconds).
const CLOCK_RESTART_S: f64 = 5.0;
/// Updates kept (enough for the road missed in a stall), and the window of arrivals the offset estimate looks at.
const KEEP: usize = 160;
const WINDOW: usize = 64;
/// Beyond this gap two updates are joined by a straight line, not the curve (it could overshoot).
const CURVE_GAP_MAX_S: f64 = 0.3;

#[derive(Clone, Copy, Debug)]
struct Sample {
    /// Sender seconds (unwrapped).
    t: f64,
    pose: PoseSample,
}

/// The pose a car is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sampled {
    pub pose: PoseSample,
    /// No newer update than the drawn time exists: the pose is extrapolated (or held).
    pub extrapolated: bool,
    /// The car just snapped (teleport, reset): callers that keep trails or smoothing of their own restart them.
    pub snapped: bool,
}

/// One remote car's updates in, its drawn pose out.
#[derive(Clone, Debug, Default)]
pub struct Interpolator {
    buf: VecDeque<Sample>,
    /// The newest sender time taken.
    last_t: Option<f64>,
    epoch: Option<u8>,
    /// Arrival minus sender time of recent updates.
    offsets: VecDeque<f64>,
    offset: Option<f64>,
    jitter: f64,
    interval: f64,
    delay: f64,
    last_now: Option<f64>,
    last_push: Option<f64>,
    /// The sender time drawn last: the wanted one (now, less the delay) on a steady link, behind it after a stall.
    shown: Option<f64>,
    /// The position drawn last, and the continuity correction's state.
    out: Option<[f32; 3]>,
    snap_pending: bool,
}

fn lerp(a: f32, b: f32, f: f32) -> f32 {
    a + (b - a) * f
}

fn lerp3(a: [f32; 3], b: [f32; 3], f: f32) -> [f32; 3] {
    [lerp(a[0], b[0], f), lerp(a[1], b[1], f), lerp(a[2], b[2], f)]
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// Normalised linear blend of two unit quaternions along the short way.
fn nlerp(a: [f32; 4], b: [f32; 4], f: f32) -> [f32; 4] {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let sign = if dot < 0.0 { -1.0 } else { 1.0 };
    let mut q = [0.0; 4];
    for i in 0..4 {
        q[i] = lerp(a[i], b[i] * sign, f);
    }
    let n = q.iter().map(|v| v * v).sum::<f32>().sqrt();
    if n > 1e-6 { q.map(|v| v / n) } else { a }
}

impl Interpolator {
    pub fn new() -> Self {
        Self { interval: 0.05, delay: 0.1, ..Self::default() }
    }

    /// When the newest update arrived (the caller's clock).
    pub fn last_push(&self) -> Option<f64> {
        self.last_push
    }

    /// The delay the car is shown behind the newest update now, seconds.
    pub fn delay(&self) -> f64 {
        self.delay
    }

    /// The sender's time of an update; `None` for one older than (or equal to) the newest taken. A clock that
    /// goes back by more than [`CLOCK_RESTART_S`] has restarted (a new session): start over.
    fn accept_time(&mut self, t: f64) -> Option<f64> {
        if let Some(last) = self.last_t {
            if t <= last {
                if last - t > CLOCK_RESTART_S && !self.buf.is_empty() {
                    self.reset();
                    self.last_t = Some(t);
                    return Some(t);
                }
                return None;
            }
        }
        self.last_t = Some(t);
        Some(t)
    }

    fn reset(&mut self) {
        self.buf.clear();
        self.offsets.clear();
        self.offset = None;
        self.jitter = 0.0;
        self.last_t = None;
        self.epoch = None;
        self.snap_pending = true;
    }

    /// An update arrived (`arrival`: seconds on the caller's steady clock). Old, repeated and reordered updates are
    /// ignored; a teleport drops the older ones and snaps.
    pub fn push(&mut self, arrival: f64, pose: PoseSample) {
        let Some(t) = self.accept_time(pose.time_s) else { return };
        if self.interval == 0.0 {
            self.interval = 0.05;
            self.delay = 0.1;
        }
        let teleport = self.epoch.is_some_and(|e| e != pose.epoch)
            || self.buf.back().is_some_and(|l| {
                let gap = (t - l.t).max(1e-3);
                let d = dist(l.pose.position, pose.position);
                d > TELEPORT_MIN_M && f64::from(d) / gap > TELEPORT_SPEED
            });
        if teleport {
            self.buf.clear();
            self.snap_pending = true;
        }
        self.epoch = Some(pose.epoch);
        if let Some(l) = self.buf.back() {
            let gap = (t - l.t).min(0.2);
            self.interval += (gap - self.interval) * 0.1;
        }
        // The offset of this update's clock to ours: the smallest of the recent ones is the least delayed.
        let off = arrival - t;
        self.offsets.push_back(off);
        while self.offsets.len() > WINDOW {
            self.offsets.pop_front();
        }
        let min = self.offsets.iter().copied().fold(f64::INFINITY, f64::min);
        self.offset.get_or_insert(min);
        let j = (off - min).max(0.0);
        let rate = if j > self.jitter { 0.5 } else { 0.02 };
        self.jitter += (j - self.jitter) * rate;
        self.buf.push_back(Sample { t, pose });
        while self.buf.len() > KEEP {
            self.buf.pop_front();
        }
        self.last_push = Some(arrival);
    }

    /// The pose to draw at `now` (the caller's clock), None before the first update.
    pub fn sample(&mut self, now: f64) -> Option<Sampled> {
        let newest = *self.buf.back()?;
        let passed = self.last_now.map_or(0.0, |l| (now - l).max(0.0));
        let dt = passed.min(0.25);
        self.last_now = Some(now);
        // Adapt the delay and the clock offset, slowly.
        let want = (self.interval * 1.5 + self.jitter * 2.0).clamp(DELAY_MIN_S, DELAY_MAX_S);
        let step = if want > self.delay { DELAY_RISE_RATE } else { DELAY_FALL_RATE } * dt;
        self.delay += (want - self.delay).clamp(-step, step);
        if let (Some(off), Some(_)) = (self.offset.as_mut(), self.offsets.front()) {
            let min = self.offsets.iter().copied().fold(f64::INFINITY, f64::min);
            let s = OFFSET_RATE * dt;
            *off += (min - *off).clamp(-s, s);
        }
        let offset = self.offset.unwrap_or(0.0);
        let want = now - offset - self.delay;
        let was = self.shown.filter(|_| !self.snap_pending);
        let ts = match was {
            // Farther behind than a stall is made up for: at once.
            Some(w) if want - w > LAG_MAX_S + passed && want <= newest.t => {
                self.snap_pending = true;
                want
            }
            Some(w) => advance(w, want, passed, newest.t),
            None => want,
        };
        self.shown = Some(ts);
        // How far the drawn time moved: what a car at its speed moves in this frame.
        let moved = was.map_or(dt, |w| ts - w) as f32;
        // Updates older than the drawn time, keeping the one just before it.
        while self.buf.len() > 2 && self.buf[1].t <= ts {
            self.buf.pop_front();
        }
        let oldest = self.buf[0];
        let (mut pose, extrapolated) = if ts <= oldest.t {
            (oldest.pose, false)
        } else if ts >= newest.t {
            (extrapolate(&newest.pose, ts - newest.t), true)
        } else {
            let i = self.buf.iter().rposition(|s| s.t <= ts).unwrap_or(0);
            let (a, b) = (self.buf[i], self.buf[i + 1]);
            (between(&a, &b, ts), false)
        };
        // Continuity: an update that disagrees with where the car was heading is eased in, not jumped to.
        let mut snapped = false;
        let target = pose.position;
        let blended = match (self.out, self.snap_pending) {
            (Some(prev), false) => {
                let k = (-(dt as f32) / BLEND_TAU_S).exp();
                // (Past the newest update the drawn time itself slows down, so the speed is the update's.)
                let v = if extrapolated { newest.pose.velocity } else { pose.velocity };
                let expected = [prev[0] + v[0] * moved, prev[1] + v[1] * moved, prev[2] + v[2] * moved];
                let err = [expected[0] - target[0], expected[1] - target[1], expected[2] - target[2]];
                let e = (err[0] * err[0] + err[1] * err[1] + err[2] * err[2]).sqrt();
                if e > BLEND_MAX_M {
                    snapped = true;
                    target
                } else {
                    [target[0] + err[0] * k, target[1] + err[1] * k, target[2] + err[2] * k]
                }
            }
            _ => {
                snapped = self.out.is_some();
                target
            }
        };
        self.snap_pending = false;
        pose.position = blended;
        self.out = Some(blended);
        Some(Sampled { pose, extrapolated, snapped })
    }
}

/// How far past the newest update the drawn time is `e` seconds after it ran out: at the clock's pace first, easing to
/// a stop at [`EXTRAPOLATE_MAX_S`].
fn eased(e: f64) -> f64 {
    let cap = f64::from(EXTRAPOLATE_MAX_S);
    let e = e.clamp(0.0, cap);
    e - e * e / (2.0 * cap)
}

/// [`eased`]'s inverse: how long ago the updates ran out for the drawn time to be `x` past the newest.
fn uneased(x: f64) -> f64 {
    let cap = f64::from(EXTRAPOLATE_MAX_S);
    cap * (1.0 - (1.0 - 2.0 * x / cap).max(0.0).sqrt())
}

/// The next drawn time after `was`, `passed` seconds later: `want` on a steady link, and behind it as long as the updates
/// have run out (`newest`) or the road missed in a stall is still being driven.
fn advance(was: f64, want: f64, passed: f64, newest: f64) -> f64 {
    let lag = want - (was + passed);
    let slew = SLEW * passed + 1e-6;
    let t = if lag.abs() <= slew {
        want
    } else if lag > 0.0 {
        let share = (lag * CATCH_UP_GAIN).clamp(CATCH_UP_MIN, CATCH_UP_MAX);
        (was + passed * (1.0 + share)).min(want)
    } else {
        // Ahead (the sender's clock was judged anew): slower, never back.
        (was + passed * (1.0 - CATCH_UP_MIN)).max(want).max(was)
    };
    if t <= newest {
        return t;
    }
    // The updates run out within this step, or have before it: the rest of it is eased.
    let since = if was > newest { uneased(was - newest) + passed } else { t - newest };
    (newest + eased(since)).max(was)
}

/// A pose whose drawn time is `x` seconds past its update: along its velocity.
fn extrapolate(p: &PoseSample, x: f64) -> PoseSample {
    let mut q = *p;
    for i in 0..3 {
        q.position[i] += p.velocity[i] * x as f32;
    }
    let slow = 1.0 - uneased(x) as f32 / EXTRAPOLATE_MAX_S;
    q.velocity = p.velocity.map(|v| v * slow);
    q
}

/// The pose between two updates at sender time `ts`.
fn between(a: &Sample, b: &Sample, ts: f64) -> PoseSample {
    let gap = b.t - a.t;
    let f = (((ts - a.t) / gap) as f32).clamp(0.0, 1.0);
    let (pa, pb) = (&a.pose, &b.pose);
    let position = if gap > CURVE_GAP_MAX_S {
        lerp3(pa.position, pb.position, f)
    } else {
        let g = gap as f32;
        let (f2, f3) = (f * f, f * f * f);
        let (h00, h10, h01, h11) = (2.0 * f3 - 3.0 * f2 + 1.0, f3 - 2.0 * f2 + f, -2.0 * f3 + 3.0 * f2, f3 - f2);
        let mut p = [0.0; 3];
        for (i, v) in p.iter_mut().enumerate() {
            *v = h00 * pa.position[i] + h10 * g * pa.velocity[i] + h01 * pb.position[i] + h11 * g * pb.velocity[i];
        }
        p
    };
    PoseSample {
        time_s: pb.time_s,
        epoch: pb.epoch,
        position,
        velocity: lerp3(pa.velocity, pb.velocity, f),
        rotation: nlerp(pa.rotation, pb.rotation, f),
        steer: lerp(pa.steer, pb.steer, f),
        throttle: lerp(pa.throttle, pb.throttle, f),
        rpm: lerp(pa.rpm, pb.rpm, f),
        speed: lerp(pa.speed, pb.speed, f),
        gear: pb.gear,
        lights: pb.lights,
        activity: pb.activity,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator (the tests need no random crate).
    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> f64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as f64) / ((1u64 << 31) as f64)
        }
    }

    /// The true car: a bend at 30 m/s with a speed that swings (positions at sender time `t`).
    fn truth(t: f64) -> ([f32; 3], [f32; 3], [f32; 4]) {
        let r = 120.0_f64;
        let speed = |t: f64| 30.0 + 6.0 * (t * 0.7).sin();
        // Integral of the speed.
        let s = 30.0 * t - 6.0 / 0.7 * ((t * 0.7).cos() - 1.0);
        let a = s / r;
        let v = speed(t);
        let pos = [(r * a.sin()) as f32, (r * (1.0 - a.cos())) as f32, 0.0];
        let vel = [(v * a.cos()) as f32, (v * a.sin()) as f32, 0.0];
        let half = (a / 2.0) as f32;
        (pos, vel, [0.0, 0.0, half.sin(), half.cos()])
    }

    fn pose_at(t: f64, epoch: u8) -> PoseSample {
        let (position, velocity, rotation) = truth(t);
        PoseSample { position, velocity, rotation, time_s: t + 1.0, epoch, ..Default::default() }
    }

    /// Updates every 50 ms of sender time, delivered with a base latency, jitter and loss (`reorder` lets late
    /// ones overtake); returns (arrival, update) in delivery order.
    fn deliveries(seconds: f64, latency: f64, jitter: f64, loss: f64, rng: &mut Rng) -> Vec<(f64, PoseSample)> {
        let mut out = Vec::new();
        let mut t = 0.0;
        while t < seconds {
            if rng.next() >= loss {
                out.push((t + latency + rng.next() * jitter, pose_at(t, 0)));
            }
            t += 0.05;
        }
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out
    }

    /// Plays the deliveries to the interpolator, drawing at `fps`; the per-frame steps and what the stage-1 way (the
    /// newest update moved along its velocity by its age, at most 0.1 s) would have drawn.
    struct Run {
        steps: Vec<f32>,
        expected: Vec<f32>,
        naive_steps: Vec<f32>,
        extrapolated: usize,
        frames: usize,
        snaps: usize,
        delays: Vec<f64>,
    }

    fn play(d: &[(f64, PoseSample)], seconds: f64, fps: f64) -> Run {
        let mut it = Interpolator::new();
        let mut next = 0;
        let mut r = Run { steps: vec![], expected: vec![], naive_steps: vec![], extrapolated: 0, frames: 0, snaps: 0, delays: vec![] };
        let (mut prev, mut naive_prev): (Option<[f32; 3]>, Option<[f32; 3]>) = (None, None);
        let mut newest: Option<(f64, PoseSample)> = None;
        let dt = 1.0 / fps;
        let mut now = 0.0;
        while now < seconds {
            while next < d.len() && d[next].0 <= now {
                it.push(d[next].0, d[next].1);
                if newest.is_none_or(|(_, n)| d[next].1.time_s > n.time_s) {
                    newest = Some((d[next].0, d[next].1));
                }
                next += 1;
            }
            if let Some(s) = it.sample(now) {
                r.frames += 1;
                r.extrapolated += usize::from(s.extrapolated);
                r.snaps += usize::from(s.snapped);
                if r.frames > 200 {
                    // After the first seconds (the delay has settled).
                    if let Some(p) = prev {
                        r.steps.push(dist(p, s.pose.position));
                        let v = (s.pose.velocity.iter().map(|v| v * v).sum::<f32>()).sqrt();
                        r.expected.push(v * dt as f32);
                    }
                    r.delays.push(it.delay());
                }
                prev = Some(s.pose.position);
            }
            if let Some((at, n)) = newest {
                let age = ((now - at) as f32).clamp(0.0, 0.1);
                let p = [n.position[0] + n.velocity[0] * age, n.position[1] + n.velocity[1] * age, n.position[2]];
                if r.frames > 200 {
                    if let Some(q) = naive_prev {
                        r.naive_steps.push(dist(q, p));
                    }
                }
                naive_prev = Some(p);
            }
            now += dt;
        }
        r
    }

    /// The biggest deviation of a frame's step from its expected step (speed times the frame time), metres.
    fn worst(steps: &[f32], expected: &[f32]) -> f32 {
        steps.iter().zip(expected).map(|(s, e)| (s - e).abs()).fold(0.0, f32::max)
    }

    #[test]
    fn a_clean_network_is_smooth_at_any_frame_rate() {
        for fps in [30.0, 60.0, 120.0, 200.0] {
            let mut rng = Rng(7);
            let d = deliveries(20.0, 0.04, 0.003, 0.0, &mut rng);
            let r = play(&d, 20.0, fps);
            let w = worst(&r.steps, &r.expected);
            assert!(w < 0.1 * 30.0 / fps as f32 * 4.0 + 0.05, "{fps} fps: step off by {w}");
            assert_eq!(r.extrapolated, 0, "{fps} fps: never extrapolates on a clean network");
            assert!(*r.delays.last().unwrap() < 0.12, "a clean network keeps a short delay");
        }
    }

    #[test]
    fn jitter_and_loss_stay_smooth_and_better_than_extrapolating_only() {
        let mut rng = Rng(42);
        // 60 ms of jitter and a fifth of the updates lost.
        let d = deliveries(40.0, 0.05, 0.06, 0.2, &mut rng);
        let r = play(&d, 40.0, 144.0);
        let w = worst(&r.steps, &r.expected);
        let naive = r.naive_steps.iter().zip(&r.expected).map(|(s, e)| (s - e).abs()).fold(0.0, f32::max);
        eprintln!("jitter 60 ms, 20% loss, 144 fps: worst step error {w:.3} m (old way {naive:.3} m), extrapolated {} of {} frames, delay {:.0} ms", r.extrapolated, r.frames, r.delays.last().unwrap() * 1000.0);
        assert!(w < 0.35, "interpolated step worst {w} m at 144 fps (30 m/s = 0.21 m a frame)");
        assert!(w < naive * 0.5, "worse than the old way: {w} against {naive}");
        assert_eq!(r.snaps, 0, "no snap without a teleport");
        // The delay grew for the jitter but stays bounded.
        let last = *r.delays.last().unwrap();
        assert!((DELAY_MIN_S..=DELAY_MAX_S).contains(&last), "delay {last}");
        // Extrapolation is rare and short: at most 0.1 s of it before the car stops.
        assert!((r.extrapolated as f64) < r.frames as f64 * 0.1, "{} of {} frames extrapolated", r.extrapolated, r.frames);
    }

    /// The updates of a link that stands still for `stall` seconds from second 6: the ones sent meanwhile are lost, or
    /// (`burst`) come together at its end.
    fn stalled(stall: f64, burst: bool) -> Vec<(f64, PoseSample)> {
        let mut rng = Rng(11);
        let mut d = deliveries(14.0, 0.04, 0.004, 0.0, &mut rng);
        for (at, _) in d.iter_mut().filter(|d| d.0 >= 6.0 && d.0 < 6.0 + stall) {
            *at = if burst { 6.0 + stall } else { f64::INFINITY };
        }
        d.retain(|d| d.0.is_finite());
        d
    }

    /// The largest step of a frame over the speed it should have (1 = the car's own), the frames it stood nearly still, the
    /// snaps, and how far it is from where it belongs two seconds after its end.
    fn after_stall(stall: f64, burst: bool, fps: f64) -> (f32, f32, usize, usize, f32) {
        let d = stalled(stall, burst);
        let (mut it, mut next) = (Interpolator::new(), 0);
        let (mut prev, mut now): (Option<[f32; 3]>, f64) = (None, 0.0);
        let (mut most, mut share, mut still, mut snaps, mut off) = (0.0f32, 0.0f32, 0, 0, 0.0);
        while now < 6.0 + stall + 2.0 {
            while next < d.len() && d[next].0 <= now {
                it.push(d[next].0, d[next].1);
                next += 1;
            }
            let Some(s) = it.sample(now) else {
                now += 1.0 / fps;
                continue;
            };
            if let Some(p) = prev.filter(|_| now > 5.0) {
                let step = dist(p, s.pose.position);
                // The car's own speed where it is drawn.
                let own = truth(now - 0.04 - it.delay()).1;
                let own = (own[0] * own[0] + own[1] * own[1]).sqrt();
                most = most.max(step);
                share = share.max(step * fps as f32 / own);
                still += usize::from(step * (fps as f32) < 6.0);
                snaps += usize::from(s.snapped);
            }
            prev = Some(s.pose.position);
            // Where it belongs: the true place, as far back as the delay is now.
            off = dist(s.pose.position, truth(now - it.offset.unwrap_or(0.0) - it.delay() - 1.0).0);
            now += 1.0 / fps;
        }
        (most, share, still, snaps, off)
    }

    /// After a stall the car makes up the road it missed at no more than [`CATCH_UP_MAX`] over its speed: no rush, no
    /// jump, at any frame rate, and two seconds later it is where it belongs.
    #[test]
    fn a_stall_is_driven_out_not_jumped() {
        for stall in [0.1, 0.25, 0.5, 1.0] {
            for burst in [false, true] {
                for fps in [30.0, 60.0, 144.0] {
                    let (most, share, still, snaps, off) = after_stall(stall, burst, fps);
                    eprintln!(
                        "stall {:4.0} ms {} {fps:3} fps: largest step {most:.2} m ({share:.2} x), {:.0} ms still, {snaps} snaps, {off:.2} m off after 2 s",
                        stall * 1000.0,
                        if burst { "late" } else { "lost" },
                        still as f64 * 1000.0 / fps
                    );
                    assert_eq!(snaps, 0, "{stall} s, {fps} fps");
                    assert!(share < 1.0 + CATCH_UP_MAX as f32 + 0.35, "{stall} s, {fps} fps: {share} times the speed");
                    assert!(off < if stall < 1.0 { 0.5 } else { 3.0 }, "{stall} s, {fps} fps: {off} m off");
                }
            }
        }
    }

    /// A car that stood in for longer than [`LAG_MAX_S`] is shown where it is at once.
    #[test]
    fn a_long_silence_snaps() {
        let (.., snaps, off) = after_stall(3.0, true, 60.0);
        assert!(snaps >= 1 && off < 0.5, "{snaps} snaps, {off} m off");
    }

    #[test]
    fn reordered_and_repeated_updates_are_ignored() {
        let mut it = Interpolator::new();
        it.push(0.0, pose_at(1.0, 0));
        it.push(0.05, pose_at(1.05, 0));
        it.push(0.06, pose_at(1.0, 0)); // repeated
        it.push(0.07, pose_at(1.02, 0)); // older than the newest
        assert_eq!(it.buf.len(), 2);
    }

    #[test]
    fn a_teleport_snaps_at_once() {
        let mut it = Interpolator::new();
        for i in 0..20 {
            let t = f64::from(i) * 0.05;
            it.push(t + 0.04, pose_at(t, 0));
        }
        let mut now = 1.1;
        let before = it.sample(now).unwrap();
        assert!(!before.snapped);
        // The sender jumped 500 m and says so with a new epoch.
        let mut far = pose_at(1.0, 1);
        far.position = [500.0, 500.0, 0.0];
        it.push(now, far);
        let mut shown = None;
        for k in 0..20 {
            now += 0.01;
            let s = it.sample(now).unwrap();
            if dist(s.pose.position, far.position) < 40.0 {
                shown = Some(k);
                break;
            }
        }
        let k = shown.expect("the car reached the new place");
        assert!(k <= 1, "snap within a frame or two, took {k}");
        // No curve through the 700 m between: nothing was drawn half way.
        // (Unepoched jump too: more than 250 m/s over 20 m.)
        let mut it = Interpolator::new();
        it.push(0.0, pose_at(1.0, 0));
        it.push(0.05, pose_at(1.05, 0));
        let mut far = pose_at(1.10, 0);
        far.position[0] += 300.0;
        it.push(0.1, far);
        assert_eq!(it.buf.len(), 1, "older updates dropped at a teleport");
    }

    #[test]
    fn extrapolation_is_short_and_eases_to_a_stop() {
        let mut it = Interpolator::new();
        for i in 0..10 {
            let t = f64::from(i) * 0.05;
            it.push(t, pose_at(t, 0));
        }
        // No more updates: the car runs out of them, goes on for 0.1 s at most and stops.
        let mut last = [0.0; 3];
        let mut now = 0.5;
        for _ in 0..200 {
            now += 0.01;
            last = it.sample(now).unwrap().pose.position;
        }
        let newest = pose_at(0.45, 0).position;
        let moved = dist(newest, last);
        assert!(moved < 30.0 * EXTRAPOLATE_MAX_S, "went on only {moved} m");
        let a = it.sample(now + 1.0).unwrap().pose.position;
        let b = it.sample(now + 2.0).unwrap().pose.position;
        assert!(dist(a, b) < 1e-3, "stopped");
    }

    #[test]
    fn nothing_before_the_first_update() {
        assert!(Interpolator::new().sample(1.0).is_none());
    }
}
