//! An online race that counts for the career (#788): the room's results go through the career's own post-race path
//! (`Profile::race_entered`, `Profile::race_end`, `Profile::settle`: the functions the offline career race calls), so
//! the career pays out exactly as after the offline event; then the native post-race save point.
//!
//! A race that goes on after the host left (#790, the takeover of #720) counts the same way: the successor's results are
//! the room's results, one list for every game. Not when this game, the successor, carried the room on alone after the
//! host only went quiet: that looks the same as this game's own link failing, and then the results are of a room of its
//! own. Without a successor the room is gone and nothing is applied (`NetEvent::Closed`).
//!
//! **Traced** (the offline path this reuses): see `career::race_end`. **Inferred** (choices for online play only;
//! offline is untouched): the race counts as one entered from its marker in the city (it pays; not the World Map's
//! list, which does not), "Races Entered" counts only a race that is applied (a quit leaves the save as it was), the
//! place is among the human finishers that are not flagged, a car that blew its engine or was totaled is a loss as
//! offline, and the race's track records and totals stay the plain online race's (none of the career's).

use ob_online::net::ResultLine;
use crate::online_race::Stage;
use crate::*;
use career::online::{CareerLine, HumanLine, counted_result};
use ob_net_proto::{FinishStatus, Scoring};

impl Game {
    /// The room's results of a race that counts for this player's career (`online_play.career_pick`): worked out from
    /// the lines (`career::online::counted_result`) and applied through the career's post-race path. Nothing happens
    /// for a plain race, a race this game did not finish or drop out of in its own run (quit, timed out), a result the
    /// server flagged, or an event that no longer counts in this save. Returns whether the career changed.
    pub(crate) fn online_career_apply(&mut self, lines: &[ResultLine]) -> bool {
        let Some((hash, setup)) = self.online_play.career_pick.take() else { return false };
        let (my_time, dropped) = match self.online_play.stage {
            Stage::Finished { time_ms } => (Some(time_ms as f32 / 1000.0), false),
            Stage::DidNotFinish => (None, true),
            _ => return false,
        };
        // The host left during the race and this game carried the room on alone (#790): the results may be of a room of
        // its own rather than the room's, so they count for nothing.
        if self.online_play.takeover.take().is_some_and(|t| t.alone()) {
            self.online_play.note("Not counted for your career: nobody else came back after the host left");
            return false;
        }
        // Still open (or replayable) in this save, with the setting on: the save may have changed since the load.
        if self.online_career_line(hash, setup) != Some(CareerLine::Counts) {
            return false;
        }
        let me = self.online_play.net.as_ref().and_then(|n| n.me);
        #[cfg(any(test, feature = "test-hooks"))]
        let me = me.or(self.online_play.test_me);
        let human: Vec<HumanLine> = lines
            .iter()
            .map(|l| HumanLine {
                me: Some(l.player) == me,
                finished: l.status == FinishStatus::Finished,
                flagged: l.flagged,
                place: l.place,
                time: l.time_ms.map(|ms| ms as f32 / 1000.0),
                score: l.score().map(|s| s as f32),
            })
            .collect();
        let Some(r) = counted_result(&human, my_time, dropped, setup.mode.scoring() == Scoring::Score) else { return false };
        let Some(event) = self.game_data.career.events.iter().find(|e| e.unlock == hash).cloned() else { return false };
        let outcome = self.career_race_apply(&event, r.won, r.margin, r.time);
        self.online_play.career_applied_at = Some(self.pacing.clocks.tick);
        self.online_play.career_note = Some(match (r.won, outcome) {
            (true, Some(o)) if o.pays => format!("Counted for your career: won - ${} and {} reputation", o.reward.1, o.reward.0),
            (true, _) => "Counted for your career: won again".to_string(),
            (false, _) if dropped => "Counted for your career: did not finish".to_string(),
            (false, _) => format!("Counted for your career: {}", crate::online_race::ordinal(r.place.min(255) as u8)),
        });
        // The native post-race save point after a win (0x4F3A09: game mode 1, save prompts on), once back in free roam.
        self.online_play.career_save_due =
            outcome.is_some_and(|o| o.won) && self.race_flow.game_mode == 1 && self.settings.save_prompts;
        true
    }

    /// A career event's race and its result, as the offline career race goes through them: entered (0x541170), its
    /// end (0x54CA70) and at once its settle (0x54C950; offline it waits for the post-race exit). `None` for an event
    /// already won, which has no outcome.
    pub(crate) fn career_race_apply(&mut self, event: &career::Event, won: bool, margin: f32, time: f32) -> Option<career::RaceOutcome> {
        let data = &self.game_data.career;
        let p = self.profile.as_mut()?;
        p.race_entered(event);
        let outcome = p.race_end(data, event, won, margin, time, false);
        if let Some(o) = outcome.as_ref() {
            p.settle(data, &self.game_data.root, event, o);
        }
        let _ = p.commit();
        outcome
    }

    /// The post-race save point a counted win is due (`career_save_due`): once the player is in free roam, out of any
    /// race, the native save point runs (autosave or the question) and the player is back in free roam after it.
    pub(crate) fn online_career_save_point(&mut self) {
        if !self.online_play.career_save_due || !matches!(self.mode, Mode::Explore) || self.online_play.stage != Stage::None {
            return;
        }
        self.online_play.career_save_due = false;
        if let Err(e) = self.save_point(false, AfterSave::Roam) {
            log::error!("online career: save point: {e:#}");
        }
    }

    /// Tests: the room events due by this tick, handed in as the connection would.
    #[cfg(any(test, feature = "test-hooks"))]
    pub(crate) fn online_test_events(&mut self) {
        let tick = self.pacing.clocks.tick;
        let due: Vec<ob_online::net::NetEvent> = {
            let v = &mut self.online_play.test_events;
            let (now, later): (Vec<_>, Vec<_>) = std::mem::take(v).into_iter().partition(|(t, _)| *t <= tick);
            *v = later;
            now.into_iter().map(|(_, e)| e).collect()
        };
        for e in due {
            self.online_event(e);
        }
    }
}
