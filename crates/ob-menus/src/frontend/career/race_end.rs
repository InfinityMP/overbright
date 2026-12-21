//! A career race's end and its settle: the one path an offline career race and an online race that counts for the
//! career (#788) both take, so the career pays out the same either way.
//!
//! **Traced** (the steps and their order; see `Game::finish_race` and `Game::settle_race`, which call these): the start
//! 0x541170 (races entered, the visit entry), the race's end 0x54CA70 (the reward 0x4A4240 / 0x532E60 / 0x513FE0, a win
//! filed 0x513390, none for an event already won 0x532EB0, no pay from the World Map's list 0x5325F0), and the settle
//! 0x54C950 (the win handler 0x541430 or the loss handler 0x528510, Rachel's hints 0x5242D0, the stage's line 0x528330).

use super::*;

/// A career race's outcome kept from its end to the settle (0x54C950): the event (its index), whether the player won,
/// the event's time, the (reputation, bank) a win earns and whether the win pays them (not for a race started from the
/// World Map's event list, 0x5325F0: career +0xD27).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RaceOutcome {
    pub event: usize,
    pub won: bool,
    pub time: f32,
    pub reward: (u32, u32),
    pub pays: bool,
}

/// The winning margin of one race on time (0x513FE0), in percent: 1 − the winner's time over the runner-up's; with no
/// runner-up that finished, 100%.
pub fn time_margin(first: f32, second: Option<f32>) -> f32 {
    match second {
        Some(second) if second > 0.0 => (1.0 - first / second) * 100.0,
        _ => 100.0,
    }
}

impl Profile {
    /// A career event entered (0x541170): career +0x872C ("Races Entered:") += 1, and the event's visit entry +6 = 2
    /// unless it is won.
    pub fn race_entered(&mut self, event: &Event) {
        self.races_entered += 1;
        self.race_started(event);
    }

    /// The race's end for a career event (0x54CA70): the reward a win earns (0x4A4240: the bank 0x532E60, the
    /// reputation by the winning `margin`, 0x513FE0 → 0x7F7AC8), a win filed in its stage record (0x513390) at once, and
    /// the outcome kept for the settle. `None` for an event already won when the race began (0x532EB0: +0xD28): no
    /// handler runs for it. `map_start`: started from the World Map's event list (0x5325F0), so the win does not pay.
    pub fn race_end(&mut self, data: &CareerData, event: &Event, won: bool, margin: f32, time: f32, map_start: bool) -> Option<RaceOutcome> {
        if self.completed.contains(&event.index) {
            return None;
        }
        let reward = race_reward(event, margin, self.race_bank(data, event));
        if won {
            self.filed.insert(event.index);
        }
        Some(RaceOutcome { event: event.index, won, time, reward, pays: !map_start })
    }

    /// Settle a career race's outcome (0x54C950): a win runs the win handler 0x541430 (cash and reputation only when it
    /// pays), a loss 0x528510 (the visit entry +6 = 4 unless won); then Rachel's hints (0x5242D0), and on a stage's end
    /// her line naming the new stage (0x528330).
    pub fn settle(&mut self, data: &CareerData, root: &Path, event: &Event, r: &RaceOutcome) {
        if r.won {
            let stage = self.stage;
            // Without the payout gate 0x513430 does not run at all: no points and no race counted (+0xE4).
            self.win_paid(data, root, event, r.time, r.pays.then_some(r.reward));
            // The stage end's 0x528330: Rachel names the new stage 15 s of driving later.
            if self.stage > stage {
                self.hints.stage_up(self.stage);
            }
        } else {
            self.lost(event);
        }
        // Won (0x541430 → 0x54152D) or lost (0x528510 → 0x528553): 0x5242D0 tells Rachel's hints.
        let stage_final = data.stages.get(event.stage as usize).is_some_and(|d| d.final_event == event.unlock);
        self.hints.race_over(event.unlock, r.won, event.category == Category::Scripted, event.stage, stage_final);
    }
}
