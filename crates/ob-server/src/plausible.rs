//! Plausibility checks on the positions a racer sends: impossible speed and jumps (teleports), and the distance
//! travelled, which a finish is held against where the server has the track's length.
//!
//! Nothing here needs track data. Every check is against the server's own clock (the moment a pose arrived), never
//! the sender's `sent_us`, so a client cannot talk its way out by lying about time. The checks are tuned to be quiet
//! on an honest game: the limits are far above any car, jitter and a lost pose only change the time between two
//! arrivals, and the game's own resets are announced by the epoch (and counted).

use ob_net_proto::Pose;

/// The limits the checks use (taken from the server config).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limits {
    /// Fastest believable speed in metres per second (a claimed speed or velocity above it, or a distance covered
    /// faster than it).
    pub max_speed_mps: f32,
    /// Distance in metres a pose may be ahead of what `max_speed_mps` allows: network jitter, bursts after a stall.
    pub slack_m: f32,
    /// Resets (epoch changes) a racer may announce in one race.
    pub max_resets: u32,
}

/// Why a pose was flagged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Violation {
    /// The pose claims a speed no car reaches.
    Speed,
    /// The car is farther from where it was than the time passed allows (a teleport).
    Jump,
    /// More resets in one race (or, in the shared world, in a minute) than a driver needs.
    Resets,
    /// Controls outside what a game sends (steering past full lock, pedals below 0 or above 1) or an orientation that
    /// is not a rotation (#760; checked in the shared world).
    Range,
}

/// The range checks a pose's decoder leaves to the server (#760): the game clamps steering to -1..1 and the pedals to
/// 0..1 before it sends them, and its orientation is a unit quaternion. A little room is left for rounding.
pub(crate) fn range_violation(p: &Pose) -> Option<Violation> {
    let q = norm([p.orientation[0], p.orientation[1], p.orientation[2]]);
    let q = (q * q + p.orientation[3] * p.orientation[3]).sqrt();
    let pedal = |x: f32| (-0.001..=1.001).contains(&x);
    let ok = (-1.001..=1.001).contains(&p.steer) && pedal(p.throttle) && pedal(p.brake) && (0.9..=1.1).contains(&q);
    (!ok).then_some(Violation::Range)
}

#[derive(Clone, Copy, Debug)]
struct Anchor {
    position: [f32; 3],
    at_us: u64,
}

/// One racer's position history, as far as the checks need it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Watch {
    anchor: Option<Anchor>,
    last_seq: u16,
    last_epoch: u8,
    last_pos: [f32; 3],
    resets: u32,
    /// Metres driven so far (the sum of the steps between newer poses; resets and flagged jumps add nothing).
    path_m: f64,
    /// The next pose counts as the newest whatever its sequence number says: the watch was handed over from another
    /// server (#720) and the racer's new connection numbers its poses afresh.
    any_seq: bool,
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f64 {
    let d = [f64::from(a[0] - b[0]), f64::from(a[1] - b[1]), f64::from(a[2] - b[2])];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn norm(v: [f32; 3]) -> f32 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Whether `a` is a later pose than `b` (sequence numbers wrap).
fn newer(a: u16, b: u16) -> bool {
    let d = a.wrapping_sub(b);
    d != 0 && d < 0x8000
}

impl Watch {
    /// What the checks hold of this racer, to hand over to the successor (#720); `None` before the first pose.
    pub fn carry(&self) -> Option<ob_net_proto::CarryWatch> {
        let a = self.anchor?;
        Some(ob_net_proto::CarryWatch {
            anchor: a.position,
            anchor_us: a.at_us,
            path_m: self.path_m as f32,
            resets: self.resets,
            epoch: self.last_epoch,
        })
    }

    /// A watch that goes on from what the previous server checked (#720): the next pose is held against the carried
    /// anchor with the time that passed since, so a gap in the poses (the host leaving) is neither free nor a jump.
    pub fn carried(c: &ob_net_proto::CarryWatch) -> Self {
        Self {
            anchor: Some(Anchor { position: c.anchor, at_us: c.anchor_us }),
            last_seq: 0,
            last_epoch: c.epoch,
            last_pos: c.anchor,
            resets: c.resets,
            path_m: f64::from(c.path_m),
            any_seq: true,
        }
    }

    /// The epoch of the last pose taken (`None` before the first).
    pub fn epoch(&self) -> Option<u8> {
        self.anchor.map(|_| self.last_epoch)
    }

    /// The metres driven so far.
    pub fn path_m(&self) -> f64 {
        self.path_m
    }

    /// Takes one pose that arrived at server time `now_us`; returns what is wrong with it, if anything. The window is
    /// how often the reference point moves forward: every pose is held against that reference, so the extra
    /// allowance cannot be spent again with every pose.
    pub fn pose(&mut self, p: &Pose, now_us: u64, window_us: u64, lim: &Limits) -> Option<Violation> {
        let mut verdict = None;
        let any_seq = std::mem::take(&mut self.any_seq);
        if norm(p.velocity) > lim.max_speed_mps || p.speed.abs() > lim.max_speed_mps {
            verdict = Some(Violation::Speed);
        }
        let Some(anchor) = self.anchor else {
            self.reset_to(p, now_us);
            return verdict;
        };
        if p.epoch != self.last_epoch {
            // The sender says it jumped (a reset, a new activity): no distance is held against it, but a driver
            // needs only a few of these in a race.
            self.resets += 1;
            self.reset_to(p, now_us);
            return verdict.or((self.resets > lim.max_resets).then_some(Violation::Resets));
        }
        let fresh = newer(p.seq, self.last_seq) || any_seq;
        let allowed =
            f64::from(lim.max_speed_mps) * (now_us.saturating_sub(anchor.at_us) as f64 / 1e6) + f64::from(lim.slack_m);
        if dist(anchor.position, p.position) > allowed {
            // Counted once: the reference moves to where the car is now.
            self.anchor = Some(Anchor { position: p.position, at_us: now_us });
            if fresh {
                self.last_seq = p.seq;
                self.last_pos = p.position;
            }
            return verdict.or(Some(Violation::Jump));
        }
        if fresh {
            self.path_m += dist(self.last_pos, p.position);
            self.last_pos = p.position;
            self.last_seq = p.seq;
            if now_us.saturating_sub(anchor.at_us) >= window_us {
                self.anchor = Some(Anchor { position: p.position, at_us: now_us });
            }
        }
        verdict
    }

    fn reset_to(&mut self, p: &Pose, now_us: u64) {
        self.anchor = Some(Anchor { position: p.position, at_us: now_us });
        self.last_seq = p.seq;
        self.last_epoch = p.epoch;
        self.last_pos = p.position;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIM: Limits = Limits { max_speed_mps: 150.0, slack_m: 30.0, max_resets: 3 };
    const W: u64 = 1_000_000;

    fn at(seq: u16, x: f32) -> Pose {
        Pose { seq, position: [x, 0.0, 0.0], orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() }
    }

    #[test]
    fn an_honest_drive_is_quiet_and_adds_up() {
        let mut w = Watch::default();
        // 100 m/s, a pose every 33 ms.
        for i in 0..300u32 {
            let t = u64::from(i) * 33_333;
            assert_eq!(w.pose(&at(i as u16, 100.0 * t as f32 / 1e6), t, W, &LIM), None);
        }
        assert!((w.path_m() - 100.0 * 299.0 * 0.033_333).abs() < 1.0);
    }

    #[test]
    fn a_jump_is_flagged_once() {
        let mut w = Watch::default();
        assert_eq!(w.pose(&at(0, 0.0), 0, W, &LIM), None);
        assert_eq!(w.pose(&at(1, 3.0), 33_000, W, &LIM), None);
        assert_eq!(w.pose(&at(2, 500.0), 66_000, W, &LIM), Some(Violation::Jump));
        // It stays at the new place: no second flag.
        assert_eq!(w.pose(&at(3, 503.0), 99_000, W, &LIM), None);
        // The jump added nothing to the distance driven.
        assert!(w.path_m() < 10.0);
    }

    #[test]
    fn small_hops_cannot_be_chained_past_the_limit() {
        let mut w = Watch::default();
        w.pose(&at(0, 0.0), 0, W, &LIM);
        let mut flagged = 0;
        // 25 m every 33 ms is 750 m/s.
        for i in 1..40u16 {
            if w.pose(&at(i, 25.0 * f32::from(i)), u64::from(i) * 33_000, W, &LIM).is_some() {
                flagged += 1;
            }
        }
        assert!(flagged >= 1);
    }

    #[test]
    fn a_claimed_speed_over_the_limit_is_flagged() {
        let mut w = Watch::default();
        let mut p = at(0, 0.0);
        p.velocity = [0.0, 0.0, 400.0];
        assert_eq!(w.pose(&p, 0, W, &LIM), Some(Violation::Speed));
        let mut p = at(1, 0.0);
        p.speed = -400.0;
        assert_eq!(w.pose(&p, 10_000, W, &LIM), Some(Violation::Speed));
    }

    #[test]
    fn a_reset_is_allowed_a_few_times_then_flagged() {
        let mut w = Watch::default();
        w.pose(&at(0, 0.0), 0, W, &LIM);
        let mut seen = Vec::new();
        for i in 1..=5u8 {
            let mut p = at(u16::from(i), 1000.0 * f32::from(i));
            p.epoch = i;
            seen.push(w.pose(&p, u64::from(i) * 100_000, W, &LIM));
        }
        assert_eq!(seen, vec![None, None, None, Some(Violation::Resets), Some(Violation::Resets)]);
    }

    #[test]
    fn an_old_pose_overtaken_by_a_newer_one_is_not_a_jump_and_does_not_count() {
        let mut w = Watch::default();
        w.pose(&at(0, 0.0), 0, W, &LIM);
        w.pose(&at(2, 6.0), 66_000, W, &LIM);
        assert_eq!(w.pose(&at(1, 3.0), 67_000, W, &LIM), None);
        assert!((w.path_m() - 6.0).abs() < 0.01);
    }

    #[test]
    fn range_checks_take_what_a_game_sends_and_nothing_past_it() {
        let ok = Pose { steer: -1.0, throttle: 1.0, brake: 0.0, ..at(0, 0.0) };
        assert_eq!(range_violation(&ok), None);
        for bad in [
            Pose { steer: 1.5, ..ok },
            Pose { throttle: -0.5, ..ok },
            Pose { brake: 1.2, ..ok },
            Pose { orientation: [0.0; 4], ..ok },
            Pose { orientation: [1.0, 1.0, 0.0, 0.0], ..ok },
        ] {
            assert_eq!(range_violation(&bad), Some(Violation::Range), "{bad:?}");
        }
    }

    #[test]
    fn sequence_numbers_wrap() {
        assert!(newer(1, 65535) && !newer(65535, 1) && !newer(5, 5));
    }
}
