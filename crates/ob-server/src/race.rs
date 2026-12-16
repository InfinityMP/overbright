//! The sprint race flow of a room: host picks, everybody loads, a server-timed countdown, finish reports, results.
//!
//! The server does not run the race: each client drives itself (ghost sync). The server only decides who takes part,
//! when "go" is, which reported times it believes, and the order.

use crate::hub::{ConnId, Hub};
use ob_net_proto::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Finished { time_ms: u32 },
    TimedOut,
    Left,
}

#[derive(Clone, Debug)]
struct Racer {
    player: u32,
    ready: bool,
    /// The outcome and when it was decided (server microseconds; ties and the order of non-finishers).
    outcome: Option<(Outcome, u64)>,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Loading { deadline: u64 },
    Countdown { go_at: u64 },
    Running { go_at: u64, first_finish: Option<u64> },
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveRace {
    sprint: u32,
    stage: Stage,
    racers: Vec<Racer>,
}

impl ActiveRace {
    pub fn is_racing(&self, player: u32) -> bool {
        self.racers.iter().any(|r| r.player == player && r.outcome.is_none())
    }

    pub fn phase(&self) -> RacePhase {
        match self.stage {
            Stage::Loading { .. } => RacePhase::Loading { sprint: self.sprint },
            Stage::Countdown { go_at } => RacePhase::Countdown { sprint: self.sprint, go_at_us: go_at },
            Stage::Running { go_at, .. } => RacePhase::Running { sprint: self.sprint, go_at_us: go_at },
        }
    }

    fn racer(&mut self, player: u32) -> Option<&mut Racer> {
        self.racers.iter_mut().find(|r| r.player == player)
    }
}

impl Hub {
    pub(crate) fn pick_sprint(&mut self, cid: ConnId, pid: u32, room: &str, sprint: u32, now: u64) {
        let Some(r) = self.rooms.get(room) else { return };
        if r.host != pid {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotHost));
        }
        if r.race.is_some() {
            return self.send(cid, ServerMsg::Error(ErrorCode::RaceBusy));
        }
        let racers: Vec<Racer> = r.players.iter().map(|&p| Racer { player: p, ready: false, outcome: None }).collect();
        let ids: Vec<u32> = racers.iter().map(|r| r.player).collect();
        let deadline = now + self.cfg.load_timeout_us;
        if let Some(r) = self.rooms.get_mut(room) {
            r.race = Some(ActiveRace { sprint, stage: Stage::Loading { deadline }, racers });
        }
        self.send_to_room(room, ServerMsg::Race(RaceEvent::Load { sprint, racers: ids }));
        self.send_room(room);
    }

    pub(crate) fn race_ready(&mut self, cid: ConnId, pid: u32, room: &str, now: u64) {
        let Some(race) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()) else {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        };
        if let (Stage::Loading { .. }, Some(r)) = (race.stage, race.racer(pid)) {
            r.ready = true;
        }
        self.advance_room(room, now);
    }

    pub(crate) fn finish_report(&mut self, cid: ConnId, pid: u32, room: &str, time_ms: u32, now: u64) {
        let (min_ms, tol, drift) = (self.cfg.min_race_ms, self.cfg.finish_tolerance_ms, self.cfg.finish_drift_permille);
        let Some(race) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()) else {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        };
        let Stage::Running { go_at, .. } = race.stage else {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        };
        let elapsed_ms = now.saturating_sub(go_at) / 1000;
        // A time cannot be shorter than the shortest sprint, nor reach beyond what has passed since go. Only the
        // server's own clock is read: its go time and the moment this report arrived. The client's wall clock never
        // enters (the report is a duration), and the allowance (a fixed part for the start offset and the network,
        // a part per thousand for a fast client clock) keeps an honest client with a drifting clock from a strike.
        if !finish_believable(time_ms, elapsed_ms, min_ms, tol, drift) {
            self.send(cid, ServerMsg::Error(ErrorCode::BadFinish));
            return self.strike_conn(cid, now);
        }
        let Some(r) = race.racer(pid) else { return };
        if r.outcome.is_some() {
            return; // reported already
        }
        r.outcome = Some((Outcome::Finished { time_ms }, now));
        if let Stage::Running { first_finish, .. } = &mut race.stage {
            first_finish.get_or_insert(now);
        }
        self.advance_room(room, now);
        self.send_room_if_exists(room);
    }

    fn send_room_if_exists(&mut self, room: &str) {
        if self.rooms.contains_key(room) {
            self.send_room(room);
        }
    }

    pub(crate) fn abort_race(&mut self, cid: ConnId, pid: u32, room: &str, _now: u64) {
        let Some(r) = self.rooms.get(room) else { return };
        if r.host != pid {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotHost));
        }
        if r.race.is_none() {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        }
        self.end_race(room, None);
    }

    /// A player is leaving the room (called before it is removed from the room's list).
    pub(crate) fn player_left_race(&mut self, room: &str, pid: u32, now: u64) {
        let Some(race) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()) else { return };
        if let Some(r) = race.racer(pid) {
            if r.outcome.is_none() {
                r.outcome = Some((Outcome::Left, now));
            }
        }
        // Advance after the player is out of the room list: do it on the next tick (cheap) unless it ends the race now.
        self.pending_advance.push(room.to_string());
    }

    /// Advances every room's race with the clock.
    pub(crate) fn advance_races(&mut self, now: u64) {
        let mut rooms: Vec<String> =
            self.rooms.iter().filter(|(_, r)| r.race.is_some()).map(|(n, _)| n.clone()).collect();
        rooms.append(&mut self.pending_advance);
        rooms.sort();
        rooms.dedup();
        for r in rooms {
            self.advance_room(&r, now);
        }
    }

    fn advance_room(&mut self, room: &str, now: u64) {
        let (countdown, straggler, race_max) =
            (self.cfg.countdown_us, self.cfg.straggler_timeout_us, self.cfg.race_max_us);
        let Some(race) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()) else { return };
        let mut changed = false;
        let mut start_countdown = None;
        let mut finished = false;
        let mut aborted = false;
        let sprint = race.sprint;
        match race.stage {
            Stage::Loading { deadline } => {
                let all_ready = race.racers.iter().filter(|r| r.outcome.is_none()).all(|r| r.ready);
                let timed_out = now >= deadline;
                if all_ready || timed_out {
                    // Whoever did not load in time is out of this race.
                    for r in race.racers.iter_mut().filter(|r| r.outcome.is_none() && !r.ready) {
                        r.outcome = Some((Outcome::Left, now));
                    }
                    if race.racers.iter().any(|r| r.outcome.is_none()) {
                        let go_at = now + countdown;
                        race.stage = Stage::Countdown { go_at };
                        start_countdown = Some(go_at);
                    } else {
                        aborted = true;
                    }
                    changed = true;
                }
            }
            Stage::Countdown { go_at } => {
                if race.racers.iter().all(|r| r.outcome.is_some()) {
                    aborted = true;
                } else if now >= go_at {
                    race.stage = Stage::Running { go_at, first_finish: None };
                    changed = true;
                }
            }
            Stage::Running { go_at, first_finish } => {
                let open = race.racers.iter().any(|r| r.outcome.is_none());
                if !open {
                    finished = true;
                } else if first_finish.is_some_and(|t| now >= t + straggler) || now >= go_at + race_max {
                    for r in race.racers.iter_mut().filter(|r| r.outcome.is_none()) {
                        r.outcome = Some((Outcome::TimedOut, now));
                    }
                    finished = true;
                }
            }
        }
        if aborted {
            return self.end_race(room, None);
        }
        if let Some(go_at_us) = start_countdown {
            self.send_to_room(room, ServerMsg::Race(RaceEvent::Countdown { go_at_us }));
        }
        if finished {
            let entries = self.rooms.get(room).and_then(|r| r.race.as_ref()).map(results).unwrap_or_default();
            return self.end_race(room, Some((sprint, entries)));
        }
        if changed {
            self.send_room_if_exists(room);
        }
    }

    /// Ends the race: results (or an abort notice) to the room, the room is idle again.
    fn end_race(&mut self, room: &str, results: Option<(u32, Vec<ResultEntry>)>) {
        if let Some(r) = self.rooms.get_mut(room) {
            r.race = None;
        }
        let ev = match results {
            Some((sprint, entries)) => RaceEvent::Results { sprint, entries },
            None => RaceEvent::Aborted,
        };
        self.send_to_room(room, ServerMsg::Race(ev));
        self.send_room_if_exists(room);
    }
}

/// Whether a reported race time can be true when `elapsed_ms` have passed on the server since the go time.
pub(crate) fn finish_believable(time_ms: u32, elapsed_ms: u64, min_ms: u32, tol_ms: u32, drift_permille: u32) -> bool {
    let allowed = elapsed_ms
        .saturating_add(u64::from(tol_ms))
        .saturating_add(elapsed_ms.saturating_mul(u64::from(drift_permille)) / 1000);
    time_ms >= min_ms && u64::from(time_ms) <= allowed
}

/// The final order: finishers by time (the earlier report first on a tie), then the others in the order they dropped.
fn results(race: &ActiveRace) -> Vec<ResultEntry> {
    let mut fin: Vec<(u32, u64, u32)> = Vec::new(); // (time, when, player)
    let mut rest: Vec<(u64, u32, FinishStatus)> = Vec::new();
    for r in &race.racers {
        match r.outcome {
            Some((Outcome::Finished { time_ms }, at)) => fin.push((time_ms, at, r.player)),
            Some((Outcome::TimedOut, at)) => rest.push((at, r.player, FinishStatus::TimedOut)),
            Some((Outcome::Left, at)) => rest.push((at, r.player, FinishStatus::Left)),
            None => {}
        }
    }
    fin.sort();
    rest.sort_by_key(|&(at, player, _)| (at, player));
    let mut out = Vec::new();
    for (i, (time_ms, _, player)) in fin.into_iter().enumerate() {
        out.push(ResultEntry {
            player,
            place: (i + 1).min(255) as u8,
            status: FinishStatus::Finished,
            time_ms: Some(time_ms),
        });
    }
    let base = out.len();
    for (i, (_, player, status)) in rest.into_iter().enumerate() {
        out.push(ResultEntry { player, place: (base + i + 1).min(255) as u8, status, time_ms: None });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::finish_believable as ok;

    #[test]
    fn the_allowance_is_fixed_plus_a_share_of_the_elapsed_time() {
        // 60 s since go, 2.5 s fixed, 2 % = 1.2 s.
        assert!(ok(63_700, 60_000, 1000, 2500, 20));
        assert!(!ok(63_701, 60_000, 1000, 2500, 20));
        assert!(ok(1000, 0, 1000, 2500, 20) && !ok(999, 60_000, 1000, 2500, 20));
        // No overflow at the extremes.
        assert!(!ok(u32::MAX, 0, 1000, 2500, 20) && ok(u32::MAX, u64::MAX, 1000, 2500, 20));
    }
}
