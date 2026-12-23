//! The server's pose outbox (#795): the poses the [`crate::Hub`] relays leave from here. A receiver that takes
//! [`features::COMPACT_POSE`](ob_net_proto::features::COMPACT_POSE) gets them compact ([`ob_net_proto::PackedPose`]),
//! several cars to a datagram; any other receiver (a 0.15 or 0.16 game), and a pose the compact form does not fit, gets
//! the full pose in a datagram of its own, at once, as before.
//!
//! **Nobody waits within a kilometre.** The pose of a car of the same room, or of a car inside the shared world's far
//! radius, leaves in the step that made it, with whatever else is there for the same receiver; while more messages are
//! already queued at the server it may share a datagram with theirs, for at most [`QUEUED_US`]. Only cars past
//! that radius ([`PoseRoute::can_wait`]) wait for company, at most
//! [`ServerConfig::pose_batch_us`](crate::ServerConfig): the game's interpolation remembers
//! an uneven arrival for seconds, so a car that was held while farther off would still be drawn late when it is near. A datagram that is full ([`MAX_POSE_BATCH`] cars) goes at once.
//!
//! The outbox holds no clock of its own: every call is given the time, so the same events give the same datagrams.

use crate::hub::ConnId;
use ob_net_proto::{DatagramDown, MAX_POSE_BATCH, PACKED_LEN, PackedPose, Pose, codec};
use std::collections::BTreeMap;

/// The longest a pose that does not wait is held while the server still has messages queued, microseconds.
pub const QUEUED_US: u64 = 2_000;

/// One pose and the connections it goes to ([`crate::Hub::take_relays`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Relay {
    pub player: u32,
    pub pose: Pose,
    pub to: Vec<(ConnId, PoseRoute)>,
}

/// How one pose travels to one receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoseRoute {
    /// The receiver takes compact poses.
    pub compact: bool,
    /// The car is past the far radius of this receiver's world, so this pose may wait for others.
    pub can_wait: bool,
}

/// The datagram that waits for one receiver: a [`DatagramDown::PoseBatch`] being written.
#[derive(Default)]
struct Held {
    /// The tag, the number of cars (one byte: at most [`MAX_POSE_BATCH`]) and the cars.
    bytes: Vec<u8>,
    cars: usize,
    /// When each pose came in, summed (for the mean wait).
    since_sum: u64,
    /// When this must leave.
    due: u64,
}

/// The variant number of [`DatagramDown::PoseBatch`].
const BATCH_TAG: u8 = 3;

/// What the outbox did, for the efficiency budget.
#[derive(Clone, Copy, Debug, Default)]
pub struct OutboxStats {
    pub poses: u64,
    pub datagrams: u64,
    /// Microseconds the poses waited, in total.
    pub waited_us: u64,
}

/// Poses waiting to leave, by receiver.
pub struct PoseOutbox {
    window_us: u64,
    held: BTreeMap<ConnId, Held>,
    /// The earliest `due` of all that waits (`None`: nothing waits). It may be early after a datagram left, never late.
    next: Option<u64>,
    pub stats: OutboxStats,
}

impl PoseOutbox {
    pub fn new(window_us: u64) -> Self {
        Self { window_us, held: BTreeMap::new(), next: None, stats: OutboxStats::default() }
    }

    /// Takes a pose for its receivers; what leaves at once (a full pose, a datagram that is full) goes into `out`. The
    /// pose is written once for all of them.
    pub fn push(&mut self, r: &Relay, now: u64, out: &mut Vec<(ConnId, Vec<u8>)>) {
        let fits = PackedPose::fits(&r.pose);
        let (mut full, mut car) = (Vec::new(), Vec::new());
        for &(to, route) in &r.to {
            if !route.compact || !fits {
                if full.is_empty() {
                    let m = DatagramDown::Pose { player: r.player, pose: r.pose };
                    let Ok(b) = codec::encode_datagram(&m) else { continue };
                    full = b;
                }
                self.stats.poses += 1;
                self.stats.datagrams += 1;
                out.push((to, full.clone()));
                continue;
            }
            if car.is_empty() {
                car = write_car(r.player, &PackedPose::pack(&r.pose));
            }
            let due = if route.can_wait { now + self.window_us } else { now };
            let h = self.held.entry(to).or_default();
            if h.cars == 0 {
                h.bytes = Vec::with_capacity(2 + car.len() * if route.can_wait { MAX_POSE_BATCH } else { 1 });
                h.bytes.extend([BATCH_TAG, 0]);
                h.due = due;
            }
            h.due = h.due.min(due);
            h.bytes.extend_from_slice(&car);
            h.cars += 1;
            h.since_sum += now;
            if h.cars >= MAX_POSE_BATCH {
                Self::emit(&mut self.stats, to, h, now, out);
            } else {
                self.next = Some(self.next.map_or(h.due, |t| t.min(h.due)));
            }
        }
    }

    /// Sends what is due.
    pub fn flush_due(&mut self, now: u64, out: &mut Vec<(ConnId, Vec<u8>)>) {
        if self.next.is_none_or(|t| now < t) {
            return;
        }
        let mut next = None;
        for (&to, h) in self.held.iter_mut() {
            if h.cars == 0 {
                continue;
            }
            if h.due <= now {
                Self::emit(&mut self.stats, to, h, now, out);
            } else {
                next = Some(next.map_or(h.due, |t: u64| t.min(h.due)));
            }
        }
        self.next = next;
    }

    /// Sends what is due while more messages are queued: what is due less than [`QUEUED_US`] stays for theirs.
    pub fn flush_overdue(&mut self, now: u64, out: &mut Vec<(ConnId, Vec<u8>)>) {
        self.flush_due(now.saturating_sub(QUEUED_US), out);
    }

    /// A receiver left: what waits for it is dropped.
    pub fn forget(&mut self, to: ConnId) {
        self.held.remove(&to);
    }

    /// When to flush next at the latest (`None`: nothing waits).
    pub fn next_due(&self) -> Option<u64> {
        self.next
    }

    fn emit(stats: &mut OutboxStats, to: ConnId, h: &mut Held, now: u64, out: &mut Vec<(ConnId, Vec<u8>)>) {
        let cars = std::mem::take(&mut h.cars);
        let mut b = std::mem::take(&mut h.bytes);
        b[1] = cars as u8;
        stats.poses += cars as u64;
        stats.waited_us += (now * cars as u64).saturating_sub(std::mem::take(&mut h.since_sum));
        stats.datagrams += 1;
        out.push((to, b));
    }
}

/// One car as it lies in a batch: the player number (a varint) and the pose's bytes.
fn write_car(player: u32, pose: &PackedPose) -> Vec<u8> {
    let mut b = Vec::with_capacity(5 + PACKED_LEN);
    let mut n = player;
    while n >= 0x80 {
        b.push(n as u8 | 0x80);
        n >>= 7;
    }
    b.push(n as u8);
    b.extend_from_slice(&pose.0);
    b
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_net_proto::codec::decode_datagram;

    const NEAR: PoseRoute = PoseRoute { compact: true, can_wait: false };
    const FAR: PoseRoute = PoseRoute { compact: true, can_wait: true };
    const OLD: PoseRoute = PoseRoute { compact: false, can_wait: true };

    fn pose(x: f32) -> Pose {
        Pose { position: [x, 0.0, 0.0], orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() }
    }

    fn relay(to: ConnId, player: u32, x: f32, route: PoseRoute) -> Relay {
        Relay { player, pose: pose(x), to: vec![(to, route)] }
    }

    /// Receiver, whether compact, the cars.
    fn decoded(out: &[(ConnId, Vec<u8>)]) -> Vec<(ConnId, bool, Vec<u32>)> {
        out.iter()
            .map(|(c, b)| match decode_datagram::<DatagramDown>(b).expect("decodes") {
                DatagramDown::PoseBatch(p) => (*c, true, p.0.iter().map(|x| x.player).collect()),
                DatagramDown::Pose { player, .. } => (*c, false, vec![player]),
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn far_cars_wait_the_window_and_leave_together() {
        let (mut o, mut out) = (PoseOutbox::new(20_000), Vec::new());
        o.push(&relay(1, 7, 1.0, FAR), 1_000, &mut out);
        o.push(&relay(1, 8, 2.0, FAR), 10_000, &mut out);
        o.push(&relay(2, 7, 1.0, FAR), 12_000, &mut out);
        o.flush_due(15_000, &mut out);
        assert!(out.is_empty(), "inside the window");
        assert_eq!(o.next_due(), Some(21_000));
        o.flush_due(21_000, &mut out);
        assert_eq!(decoded(&out), vec![(1, true, vec![7, 8])]);
        assert_eq!(o.next_due(), Some(32_000));
        out.clear();
        o.flush_due(32_000, &mut out);
        assert_eq!(decoded(&out), vec![(2, true, vec![7])]);
        assert_eq!(o.next_due(), None);
        assert_eq!((o.stats.poses, o.stats.datagrams, o.stats.waited_us), (3, 2, 20_000 + 11_000 + 20_000));
    }

    #[test]
    fn a_near_car_leaves_in_its_step_and_takes_the_waiting_ones_along() {
        let (mut o, mut out) = (PoseOutbox::new(20_000), Vec::new());
        o.push(&relay(1, 7, 1.0, FAR), 1_000, &mut out);
        o.push(&relay(1, 8, 2.0, NEAR), 5_000, &mut out);
        o.flush_due(5_000, &mut out);
        assert_eq!(decoded(&out), vec![(1, true, vec![7, 8])]);
        out.clear();
        // With messages still queued it stays for theirs, 2 ms at most.
        o.push(&relay(1, 8, 2.0, NEAR), 40_000, &mut out);
        o.flush_overdue(40_100, &mut out);
        assert!(out.is_empty());
        o.push(&relay(1, 9, 2.0, NEAR), 40_200, &mut out);
        o.flush_overdue(42_000, &mut out);
        assert_eq!(decoded(&out), vec![(1, true, vec![8, 9])]);
    }

    #[test]
    fn a_receiver_without_the_bit_and_a_pose_that_does_not_fit_get_the_full_pose_at_once() {
        let (mut o, mut out) = (PoseOutbox::new(20_000), Vec::new());
        o.push(&relay(1, 7, 1.0, OLD), 0, &mut out);
        o.push(&relay(2, 7, 50_000.0, NEAR), 0, &mut out);
        assert_eq!(decoded(&out), vec![(1, false, vec![7]), (2, false, vec![7])]);
        assert_eq!(o.next_due(), None);
    }

    #[test]
    fn a_full_datagram_goes_at_once_and_fits_the_cap() {
        let (mut o, mut out) = (PoseOutbox::new(1_000_000), Vec::new());
        for i in 0..MAX_POSE_BATCH as u32 {
            o.push(&relay(1, u32::MAX - i, 1e4, FAR), 5, &mut out);
        }
        assert_eq!(out.len(), 1);
        assert!(out[0].1.len() <= ob_net_proto::MAX_DATAGRAM, "{}", out[0].1.len());
        o.flush_due(2_000_000, &mut out);
        assert_eq!((out.len(), o.next_due()), (1, None), "nothing is left");
    }

    /// The hand-written datagram is the one the codec writes.
    #[test]
    fn a_batch_is_the_codecs_bytes() {
        let (mut o, mut out) = (PoseOutbox::new(0), Vec::new());
        let mut cars = Vec::new();
        for player in [0, 127, 128, 16_384, u32::MAX] {
            let r = Relay { player, pose: pose(player as f32 % 999.0), to: vec![(1, NEAR), (2, FAR), (3, OLD)] };
            o.push(&r, 7, &mut out);
            cars.push(ob_net_proto::BatchedPose { player, pose: PackedPose::pack(&r.pose) });
        }
        out.clear();
        o.flush_due(7, &mut out);
        let want = codec::encode_datagram(&DatagramDown::PoseBatch(ob_net_proto::PoseBatch(cars))).unwrap();
        assert_eq!(out, vec![(1, want.clone()), (2, want)]);
    }

    #[test]
    fn a_receiver_that_left_gets_nothing() {
        let (mut o, mut out) = (PoseOutbox::new(20_000), Vec::new());
        o.push(&relay(9, 3, 0.0, FAR), 100, &mut out);
        o.forget(9);
        o.flush_due(1_000_000, &mut out);
        assert!(out.is_empty());
        assert_eq!(o.next_due(), None);
    }
}
