//! Clock sync: the offset between this client's clock and the server's.
//!
//! The client sends a ping stamped with its own clock `t0`; the server answers with its clock `ts` at arrival; the
//! answer reaches the client at `t3`. Assuming the way back takes as long as the way there, the server clock reads
//! `ts + rtt/2` at `t3`, so `offset = ts + rtt/2 - t3` (server minus client).
//!
//! Without assuming anything about the two legs, one answer still pins the offset into a hard range: the server read
//! `ts` somewhere between `t0` and `t3`, so `ts - t3 <= offset <= ts - t0`. Every answer of the window narrows that
//! range, the lower end through the answer with the quickest way back, the upper end through the one with the
//! quickest way there; the estimate is the middle of what is left. On a jittery link that is much tighter than the
//! single answer with the smallest round trip (which needs both legs of one answer to be quick at once), and slow,
//! queued or late-stamped answers cannot pull it off: they only give looser ranges. Should the ranges not overlap
//! (the two clocks drifted apart over the window), the answer with the smallest round trip is used.

use std::collections::VecDeque;

const WINDOW: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Sample {
    rtt_us: u64,
    offset_us: i64,
}

/// The offset estimate.
#[derive(Clone, Debug, Default)]
pub struct ClockSync {
    samples: VecDeque<Sample>,
    /// The first guess from the server hello (no round trip known).
    hello_offset_us: Option<i64>,
}

impl ClockSync {
    pub fn new() -> Self {
        Self::default()
    }

    /// The server said its clock was `server_us` when the hello arrived here at local time `local_us`.
    pub fn note_hello(&mut self, server_us: u64, local_us: u64) {
        self.hello_offset_us = Some(server_us as i64 - local_us as i64);
    }

    /// One ping answer: sent at `t0`, answered at server time `ts`, back at `t3` (local clock, microseconds).
    pub fn add_sample(&mut self, t0: u64, ts: u64, t3: u64) {
        if t3 < t0 {
            return;
        }
        let rtt_us = t3 - t0;
        let offset_us = ts as i64 + (rtt_us / 2) as i64 - t3 as i64;
        if self.samples.len() == WINDOW {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample { rtt_us, offset_us });
    }

    fn best(&self) -> Option<Sample> {
        self.samples.iter().min_by_key(|s| s.rtt_us).copied()
    }

    /// Server clock minus local clock, microseconds.
    pub fn offset_us(&self) -> i64 {
        if let (Some(lo), Some(hi)) = (
            self.samples.iter().map(|s| s.offset_us.saturating_sub((s.rtt_us / 2) as i64)).max(),
            self.samples.iter().map(|s| s.offset_us.saturating_add((s.rtt_us - s.rtt_us / 2) as i64)).min(),
        ) && lo <= hi
        {
            return ((lo as i128 + hi as i128) / 2) as i64;
        }
        self.best().map(|s| s.offset_us).or(self.hello_offset_us).unwrap_or(0)
    }

    /// The best recent round trip, microseconds (`None` before the first answer).
    pub fn rtt_us(&self) -> Option<u64> {
        self.best().map(|s| s.rtt_us)
    }

    /// The server's clock at local time `local_us`.
    pub fn server_time_us(&self, local_us: u64) -> u64 {
        (local_us as i64 + self.offset_us()).max(0) as u64
    }

    /// Local time at which the server clock reads `server_us`.
    pub fn local_time_us(&self, server_us: u64) -> i64 {
        server_us as i64 - self.offset_us()
    }

    pub fn samples(&self) -> usize {
        self.samples.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symmetric_path_gives_the_true_offset() {
        let mut c = ClockSync::new();
        // server = local + 5_000_000; one-way 20 ms each way
        c.add_sample(1_000_000, 1_000_000 + 20_000 + 5_000_000, 1_040_000);
        assert_eq!(c.offset_us(), 5_000_000);
        assert_eq!(c.rtt_us(), Some(40_000));
        assert_eq!(c.server_time_us(2_000_000), 7_000_000);
        assert_eq!(c.local_time_us(7_000_000), 2_000_000);
    }

    #[test]
    fn the_smallest_round_trip_wins() {
        let mut c = ClockSync::new();
        c.add_sample(0, 500_000 + 100_000, 200_000); // slow, skewed answer: offset 500_000 - ... wrong by 50 ms
        c.add_sample(1_000_000, 1_010_000 + 500_000, 1_020_000); // fast, true offset 500_000
        assert_eq!(c.offset_us(), 500_000);
    }

    /// One answer over legs `up` and `down` ms, with the server clock `true_off` ahead, the ping sent at `t0`.
    fn answer(c: &mut ClockSync, true_off: i64, t0: u64, up: u64, down: u64) {
        let ts = (t0 as i64 + up as i64 * 1000 + true_off) as u64;
        c.add_sample(t0, ts, t0 + (up + down) * 1000);
    }

    #[test]
    fn quick_legs_of_different_answers_combine() {
        // An awful link: no answer has both legs quick, but one has a quick way there and another a quick way back.
        let off = 3_000_000;
        let mut c = ClockSync::new();
        answer(&mut c, off, 0, 80, 170); // round trip 250, alone 45 ms off
        answer(&mut c, off, 250_000, 172, 82); // round trip 254, alone 45 ms off the other way
        answer(&mut c, off, 500_000, 150, 95); // round trip 245: the smallest, alone 27 ms off
        // The range is [off - 82 ms, off + 80 ms]: the middle is 1 ms off.
        assert!((c.offset_us() - off).abs() <= 1_000, "{}", c.offset_us() - off);
        assert_eq!(c.rtt_us(), Some(245_000));
    }

    #[test]
    fn late_answers_cannot_pull_the_estimate() {
        let off = -2_000_000;
        let mut c = ClockSync::new();
        answer(&mut c, off, 0, 76, 78);
        let before = c.offset_us();
        // Starved threads, a stalled server loop: answers far slower on one leg or both.
        answer(&mut c, off, 250_000, 600, 90);
        answer(&mut c, off, 500_000, 90, 700);
        answer(&mut c, off, 750_000, 400, 400);
        assert_eq!(c.offset_us(), before);
        assert!((c.offset_us() - off).abs() <= 1_000);
    }

    #[test]
    fn ranges_that_do_not_meet_fall_back_to_the_smallest_round_trip() {
        // The clocks drifted: the second answer's range lies wholly above the first one's.
        let mut c = ClockSync::new();
        c.add_sample(0, 1_000_000 + 10_000, 20_000); // offset in [990 ms, 1010 ms]
        c.add_sample(100_000, 1_150_000 + 15_000, 130_000); // offset in [1035 ms, 1065 ms], round trip 30 ms
        assert_eq!(c.offset_us(), 1_000_000);
    }

    #[test]
    fn hello_is_a_first_guess_only() {
        let mut c = ClockSync::new();
        assert_eq!(c.offset_us(), 0);
        c.note_hello(9_000_000, 1_000_000);
        assert_eq!(c.offset_us(), 8_000_000);
        c.add_sample(0, 7_010_000, 20_000);
        assert_eq!(c.offset_us(), 7_000_000);
    }

    #[test]
    fn nonsense_samples_do_not_panic() {
        let mut c = ClockSync::new();
        c.add_sample(10, 0, 5);
        c.add_sample(0, u64::MAX, 1);
        let _ = c.offset_us();
        let _ = c.server_time_us(0);
    }
}
