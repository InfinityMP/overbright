//! Clock sync: the offset between this client's clock and the server's.
//!
//! The client sends a ping stamped with its own clock `t0`; the server answers with its clock `ts` at arrival; the
//! answer reaches the client at `t3`. Assuming the way back takes as long as the way there, the server clock reads
//! `ts + rtt/2` at `t3`, so `offset = ts + rtt/2 - t3` (server minus client). Queueing delay only ever makes a
//! sample's round trip longer, so the sample with the smallest round trip among the last few is the best one.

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
