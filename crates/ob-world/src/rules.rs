//! The rules a verified session runs under ([`SessionRules`]): what is fixed (so every PC computes the same
//! sequence of ticks and random draws) and what is forbidden (a run that falls behind further than the rules allow
//! is marked not verifiable). The rules are **off** for single-player and never switched on there: with
//! [`SessionRules::OFF`] every function here gives what the offline game does, and the offline game is
//! byte-identical (the tests below and the gate's parity).
//!
//! Three rules:
//! - **No dropped ticks.** Offline, a drawn frame takes at most 3 ticks (2 in a scene that holds the cars) and the
//!   time beyond is dropped, so a slow PC slows the game down. Under the rules the world steps without drawing to
//!   catch up, up to [`CATCH_UP_CAP`] ticks in one frame ([`SessionRules::cap_of`]); a frame that would pass it
//!   drops the rest as offline does and marks the run not verifiable ([`Verdict`]) instead of falling ever further
//!   behind.
//! - **Sound draws on its own generator.** Natively (rules off) the sound's random draws are the shared generator's
//!   (the original's 0x7EA624). Under the rules the game makes every sound draw (the tick's sounds and the sound-only
//!   set-up draws, those made while a race loads included) on a generator of the sound's own (the game's
//!   `Game::sound_rng`), so how many there are (the device's playback, the playlist, sound on or off) never moves the
//!   shared sequence. The sound part of a tick still runs whether a device plays or not
//!   ([`SessionRules::sound_part_runs`]; a silent mixer stands in when sound is off or no device exists), which the
//!   shared sequence no longer needs.
//! - **Inputs are always recorded.** A run recorded with the rules on carries its inputs
//!   ([`SessionRules::channels`]).
use ob_core::frame_clock::Rate;

/// The most ticks one drawn frame takes under the rules: 60 (one second of play in one frame, about the slowest
/// frame a verified run may have: below 1 fps). A frame that needs more is the run's catch-up failing.
pub const CATCH_UP_CAP: u32 = 60;

/// The rules a session runs under. [`SessionRules::default`] is [`SessionRules::OFF`]: single-player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionRules {
    /// A verified (online) session: the rules above apply.
    pub verified: bool,
}

impl SessionRules {
    /// Single-player: nothing is changed.
    pub const OFF: SessionRules = SessionRules { verified: false };
    /// A verified session.
    pub const VERIFIED: SessionRules = SessionRules { verified: true };

    /// Whether the rules are on.
    pub fn is_on(&self) -> bool {
        self.verified
    }

    /// `rate` as this session runs it: the same period and dt, the catch-up cap [`CATCH_UP_CAP`] under the rules
    /// (the rate's own, 3 or 2, offline).
    pub fn cap_of(&self, rate: Rate) -> Rate {
        if self.verified { Rate { cap: CATCH_UP_CAP, ..rate } } else { rate }
    }

    /// Whether the sound part of a tick (its random draws) runs: always under the rules, else only with a sound
    /// device's mixer (`audio_open`).
    pub fn sound_part_runs(&self, audio_open: bool) -> bool {
        self.verified || audio_open
    }

    /// Whether a mixer with no device must stand in because none is open: the rules are on and the sound part has
    /// nothing to run on.
    pub fn needs_silent_mixer(&self, audio_open: bool) -> bool {
        self.verified && !audio_open
    }

    /// The run file's channels for a recording asked with `asked`: the inputs always under the rules.
    pub fn channels(&self, asked: crate::stream::Channels) -> crate::stream::Channels {
        crate::stream::Channels { inputs: asked.inputs || self.verified, ..asked }
    }
}

/// Whether a run kept to the rules: verifiable, or marked not verifiable once a frame passed the catch-up cap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Verdict {
    /// Drawn frames that passed the cap.
    pub frames_over: u32,
    /// The real time dropped in them (`frame_clock::UNITS`).
    pub dropped_units: i64,
}

impl Verdict {
    /// The run is verifiable (no frame passed the cap).
    pub fn is_verifiable(&self) -> bool {
        self.frames_over == 0
    }

    /// A drawn frame that dropped `dropped_units` of real time at the cap. Offline (rules off) nothing is marked:
    /// dropping time there is the game's normal slowing down.
    pub fn note_frame(&mut self, rules: &SessionRules, dropped_units: i64) {
        if rules.verified && dropped_units > 0 {
            self.frames_over += 1;
            self.dropped_units += dropped_units;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_core::frame_clock::{RACE, SCENE, TickClock, UNITS};

    #[test]
    fn the_rules_are_off_by_default_and_change_nothing_off() {
        assert_eq!(SessionRules::default(), SessionRules::OFF);
        assert!(!SessionRules::OFF.is_on());
        for rate in [RACE, SCENE] {
            assert_eq!(SessionRules::OFF.cap_of(rate), rate);
        }
        assert!(!SessionRules::OFF.sound_part_runs(false));
        assert!(SessionRules::OFF.sound_part_runs(true));
        assert!(!SessionRules::OFF.needs_silent_mixer(false));
        let asked = crate::stream::Channels { drive: true, hash: false, inputs: false, ai: true };
        assert_eq!(SessionRules::OFF.channels(asked), asked);
    }

    #[test]
    fn the_rules_fix_sound_draws_and_the_inputs() {
        let r = SessionRules::VERIFIED;
        assert!(r.sound_part_runs(false) && r.sound_part_runs(true));
        assert!(r.needs_silent_mixer(false) && !r.needs_silent_mixer(true));
        let c = r.channels(crate::stream::Channels::default());
        assert!(c.inputs && !c.drive && !c.hash && !c.ai);
        assert_eq!(r.cap_of(RACE).cap, CATCH_UP_CAP);
        assert_eq!(r.cap_of(SCENE).cap, CATCH_UP_CAP);
        assert_eq!(r.cap_of(RACE).period, RACE.period);
    }

    /// Frames of `fps` for `seconds` under `rules`: every tick's dt bits, and the verdict.
    fn frames(rules: &SessionRules, fps: i64, seconds: i64, rate: Rate) -> (Vec<u32>, Verdict) {
        let mut clock = TickClock::default();
        let (mut dts, mut verdict) = (Vec::new(), Verdict::default());
        for _ in 0..fps * seconds {
            let mut f = clock.begin(UNITS / fps);
            while let Some(dt) = clock.tick(&mut f, rules.cap_of(rate)) {
                dts.push(dt.to_bits());
            }
            verdict.note_frame(rules, f.dropped);
        }
        (dts, verdict)
    }

    #[test]
    fn a_slow_pc_steps_every_tick_and_a_fast_one_gives_the_same_ticks() {
        let on = SessionRules::VERIFIED;
        let (slow, v15) = frames(&on, 15, 20, RACE);
        let (fast, v200) = frames(&on, 200, 20, RACE);
        assert!(v15.is_verifiable() && v200.is_verifiable());
        // The same ticks (count and every dt) up to the last one the 15 fps frame boundary leaves in the accumulator.
        let n = slow.len().min(fast.len());
        assert!(slow.len().abs_diff(fast.len()) <= 1, "{} vs {}", slow.len(), fast.len());
        assert_eq!(slow[..n], fast[..n]);
        assert!(n >= 1199);
        // Offline 15 fps takes 4 ticks a frame: over the cap of 3, so time is dropped and the game slows down.
        let (off, voff) = frames(&SessionRules::OFF, 15, 20, RACE);
        assert!(off.len() < 1000, "{}", off.len());
        assert!(voff.is_verifiable(), "offline nothing is marked");
    }

    #[test]
    fn a_frame_past_the_catch_up_cap_marks_the_run_not_verifiable() {
        // A frame of 2 s (a PC at half a frame a second): 120 ticks wanted, 60 allowed.
        let run = |rules: &SessionRules| {
            let mut clock = TickClock::default();
            let (mut n, mut verdict) = (0usize, Verdict::default());
            for _ in 0..4 {
                let mut f = clock.begin(2 * UNITS);
                while clock.tick(&mut f, rules.cap_of(RACE)).is_some() {
                    n += 1;
                }
                verdict.note_frame(rules, f.dropped);
            }
            (n, verdict)
        };
        let (n, v) = run(&SessionRules::VERIFIED);
        assert!(!v.is_verifiable());
        assert_eq!(v.frames_over, 4);
        assert!(n <= 4 * CATCH_UP_CAP as usize);
        // The same frames offline are never marked.
        assert!(run(&SessionRules::OFF).1.is_verifiable());
    }

    #[test]
    fn rules_off_take_the_offline_ticks_exactly() {
        // Rules off: the same dts as the clock with the rate's own cap, at every frame rate.
        for fps in [15, 30, 60, 120, 200] {
            let mut a = TickClock::default();
            let mut b = TickClock::default();
            for _ in 0..fps * 5 {
                let mut fa = a.begin(UNITS / fps);
                let mut fb = b.begin(UNITS / fps);
                loop {
                    let (x, y) = (a.tick(&mut fa, SessionRules::OFF.cap_of(RACE)), b.tick(&mut fb, RACE));
                    assert_eq!(x.map(f32::to_bits), y.map(f32::to_bits));
                    if x.is_none() {
                        break;
                    }
                }
                assert_eq!((fa, a), (fb, b));
            }
        }
    }
}
