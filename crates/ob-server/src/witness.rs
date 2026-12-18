//! Witnessed runs (#732, docs/developing/verified-protocol.md "Witnessed runs"): while a player drives a trial the game
//! streams the run's input lines to the server, which stamps each arrival with its own clock. [`Pacer`] checks that
//! the run's own time (the sum of its ticks' `dt`) kept pace with that clock: honest driving at any frame rate arrives
//! with a lag that only moves by the network's latency and jitter; a game slowed down (or paused) to drive it falls
//! behind further and further, and inputs replayed faster than they were driven run ahead. The lag (arrival minus run
//! time) may move by at most the allowance [`Rules::allowed`] over the whole run; past that the run is not witnessed
//! (it can still verify). The same allowance covers a short network drop: the inputs then arrive late and in a burst.
//!
//! The pacer also hashes the lines as they arrive, so the run submitted afterwards is witnessed only when its input
//! lines are exactly the ones that came live ([`input_digest`]).

use sha2::{Digest, Sha256};
use std::time::Duration;

/// How much the arrivals may stray from the run's own clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    /// The fixed allowance: latency changes, jitter, batching, a short drop, a hitch of the game.
    pub slack: Duration,
    /// Plus this share of the run's time (clocks of two machines drift apart a little).
    pub drift: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self { slack: Duration::from_secs(3), drift: 0.005 }
    }
}

impl Rules {
    /// The allowance (s) after `run_s` seconds of run time.
    pub fn allowed(&self, run_s: f64) -> f64 {
        self.slack.as_secs_f64() + self.drift * run_s.max(0.0)
    }
}

/// The longest tick a run may claim (s): the game's ticks are 1/60 s while driving and 1/30 s in a scene that holds
/// the cars; a longer one is no tick the game makes.
const MAX_DT: f64 = 0.1;

/// One witnessed stream's state: the next tick, the run's time so far, the lag's range, the lines' hash.
#[derive(Clone, Debug)]
pub struct Pacer {
    rules: Rules,
    next_tick: u64,
    run_s: f64,
    lag: Option<(f64, f64)>,
    digest: Sha256,
    bytes: u64,
    /// Why the stream is no longer witnessed (the first reason).
    broken: Option<String>,
}

/// What a finished stream left: whether it kept pace (Err: why not), its ticks and the hash of its lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Witnessed {
    pub kept: Result<(), String>,
    pub ticks: u64,
    pub digest: [u8; 32],
}

impl Pacer {
    pub fn new(rules: Rules) -> Self {
        Self { rules, next_tick: 0, run_s: 0.0, lag: None, digest: Sha256::new(), bytes: 0, broken: None }
    }

    /// The bytes of lines taken so far.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    fn fail(&mut self, why: String) {
        if self.broken.is_none() {
            self.broken = Some(why);
        }
    }

    /// One `Inputs` message, arrived at `now_s` (the server's clock, s): its lines (each `I <tick> <dt> ...` and a
    /// newline, already validated as such).
    pub fn feed(&mut self, lines: &str, now_s: f64) {
        self.bytes += lines.len() as u64;
        for l in lines.split_terminator('\n') {
            self.digest.update(l.as_bytes());
            self.digest.update(b"\n");
            let mut w = l.split(' ').skip(1);
            let tick = w.next().and_then(|t| t.parse::<u64>().ok());
            let dt = w.next().and_then(|t| t.parse::<f32>().ok()).map(f64::from);
            match (tick, dt) {
                (Some(t), Some(dt)) if t == self.next_tick && dt.is_finite() && dt > 0.0 && dt <= MAX_DT => {
                    self.next_tick += 1;
                    self.run_s += dt;
                }
                (Some(t), Some(_)) if t != self.next_tick => {
                    self.fail(format!("its inputs skipped from tick {} to {t}", self.next_tick));
                    self.next_tick = t.saturating_add(1);
                }
                _ => {
                    self.fail(format!("its input of tick {} is not one the game writes", self.next_tick));
                    self.next_tick += 1;
                }
            }
        }
        let lag = now_s - self.run_s;
        let (lo, hi) = self.lag.map_or((lag, lag), |(lo, hi)| (lo.min(lag), hi.max(lag)));
        self.lag = Some((lo, hi));
        let allowed = self.rules.allowed(self.run_s);
        if hi - lo > allowed {
            let at = self.run_s;
            if lag >= hi {
                self.fail(format!(
                    "at {at:.1} s it was {:.1} s behind the clock (a pause, a slowed game or a network drop longer \
                     than {:.1} s)",
                    hi - lo,
                    allowed
                ));
            } else {
                self.fail(format!(
                    "at {at:.1} s its inputs came {:.1} s faster than the clock (inputs replayed fast, or a drop \
                     longer than {:.1} s caught up)",
                    hi - lo,
                    allowed
                ));
            }
        }
    }

    /// The stream ended (`WitnessEnd`).
    pub fn finish(self) -> Witnessed {
        let kept = match (self.broken, self.next_tick) {
            (Some(why), _) => Err(why),
            (None, 0) => Err("no inputs arrived".into()),
            (None, _) => Ok(()),
        };
        Witnessed { kept, ticks: self.next_tick, digest: self.digest.finalize().into() }
    }
}

/// The ticks and the hash of a run file's input lines, as [`Pacer`] hashes the lines that came live.
pub fn input_digest(text: &str) -> (u64, [u8; 32]) {
    let mut h = Sha256::new();
    let mut n = 0;
    for l in text.lines().filter(|l| l.starts_with("I ")) {
        h.update(l.as_bytes());
        h.update(b"\n");
        n += 1;
    }
    (n, h.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(t: u64, dt: f32) -> String {
        format!("I {t} {dt} 1 0 0 0 - 0 0 0\n")
    }

    /// Streams `secs` of 60 Hz ticks (the game's 30, 29, 31 of 1/1800 s), a message every `batch` ticks, arriving at
    /// `arrive(run time of the batch's last tick)`.
    fn stream(secs: f64, batch: usize, arrive: impl Fn(f64) -> f64) -> (Witnessed, String) {
        let mut p = Pacer::new(Rules::default());
        let mut text = String::new();
        let (mut t, mut run) = (0u64, 0f64);
        let pattern = [30.0f32, 29.0, 31.0];
        let mut msg = String::new();
        while run < secs {
            let dt = pattern[t as usize % 3] * (1.0 / 1800.0);
            msg.push_str(&line(t, dt));
            run += f64::from(dt);
            t += 1;
            if t as usize % batch == 0 {
                p.feed(&msg, arrive(run));
                text.push_str(&msg);
                msg.clear();
            }
        }
        if !msg.is_empty() {
            p.feed(&msg, arrive(run));
            text.push_str(&msg);
        }
        (p.finish(), text)
    }

    #[test]
    fn a_run_in_time_with_the_clock_is_witnessed_whatever_the_batching_and_latency() {
        for batch in [1, 2, 6, 12] {
            // 120 ms latency, jitter of +-80 ms.
            let (w, text) = stream(90.0, batch, |r| 5.0 + r + 0.12 + 0.08 * (r * 7.3).sin());
            assert_eq!(w.kept, Ok(()), "batch {batch}");
            assert_eq!((w.ticks, w.digest), input_digest(&text));
        }
    }

    #[test]
    fn a_slowed_or_sped_up_run_is_not_witnessed() {
        // Half speed: the run's 90 s took 180 s.
        let (w, _) = stream(90.0, 6, |r| 2.0 * r);
        let why = w.kept.unwrap_err();
        assert!(why.contains("behind the clock"), "{why}");
        // 5 % slower over 90 s: 4.5 s, past 3 s + 0.45 s.
        assert!(stream(90.0, 6, |r| 1.05 * r).0.kept.is_err());
        // 2 % slower over 90 s: 1.8 s, within the allowance (the honest limit of the rule).
        assert_eq!(stream(90.0, 6, |r| 1.02 * r).0.kept, Ok(()));
        // Replayed at double speed.
        let why = stream(90.0, 6, |r| 0.5 * r).0.kept.unwrap_err();
        assert!(why.contains("faster than the clock"), "{why}");
    }

    #[test]
    fn a_short_drop_keeps_the_mark_and_a_long_one_does_not() {
        // Nothing arrives between 30 and 32.5 s of the run, then everything at once.
        let drop = |len: f64| move |r: f64| if (30.0..30.0 + len).contains(&r) { 30.0 + len + 0.05 } else { r + 0.05 };
        assert_eq!(stream(60.0, 6, drop(2.5)).0.kept, Ok(()));
        let why = stream(60.0, 6, drop(6.0)).0.kept.unwrap_err();
        assert!(why.contains("network drop longer than"), "{why}");
    }

    #[test]
    fn a_gap_in_the_ticks_or_a_tick_the_game_does_not_make_breaks_the_stream() {
        let mut p = Pacer::new(Rules::default());
        p.feed(&format!("{}{}", line(0, 1.0 / 60.0), line(2, 1.0 / 60.0)), 0.0);
        assert!(p.finish().kept.unwrap_err().contains("skipped from tick 1 to 2"));
        let mut p = Pacer::new(Rules::default());
        p.feed(&line(0, 0.5), 0.0);
        assert!(p.finish().kept.unwrap_err().contains("not one the game writes"));
        assert_eq!(Pacer::new(Rules::default()).finish().kept, Err("no inputs arrived".into()));
    }
}
