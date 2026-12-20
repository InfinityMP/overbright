//! Player challenges (version 6, #778, [`features::CHALLENGES`]): a player challenges another player of its room or
//! world instance to a two-player race, with enumerated rows only (race mode, track, laps, direction); the other one
//! accepts or declines. An accepted challenge runs as a race of its own for the two of them (the room's race flow:
//! load, the server's countdown, finish reports, results), beside whatever the room or the world does, and its result
//! counts only when the server saw both cars race.
//!
//! Every rule is the server's: who may challenge whom (both took the feature, both free, one open challenge per
//! player), the allowance (the lobby's), the expiry, the race check (the server's track data), and the verdict.
//! "Saw both cars race" is measured on the server's own clock from the poses it took from each racer while the race
//! ran (the pose rate limit paces them, so the count is the same at any frame rate) and the distance its plausibility
//! watch checked in them.

use crate::hub::{ConnId, Hub};
use crate::plausible::Limits;
use crate::race::ActiveRace;
use ob_net_proto::*;
use std::collections::BTreeMap;

/// A challenge waiting for its answer.
#[derive(Clone, Debug)]
struct Open {
    from: u32,
    to: u32,
    room: String,
    race: ChallengeRace,
    until_us: u64,
}

/// What the server saw of one racer while the race ran.
#[derive(Clone, Copy, Debug, Default)]
struct Sight {
    poses: u32,
    first_us: Option<u64>,
    last_us: u64,
    /// When its race ended (its finish, its report, its leave), server clock.
    ended_us: Option<u64>,
}

/// An accepted challenge's race.
#[derive(Clone, Debug)]
struct Running {
    players: [u32; 2],
    race: ActiveRace,
    sight: [Sight; 2],
}

/// The server's challenges.
#[derive(Debug, Default)]
pub(crate) struct Challenges {
    last: u32,
    open: BTreeMap<u32, Open>,
    running: BTreeMap<u32, Running>,
}

impl Challenges {
    /// The challenge race this player is in now, by its challenge number.
    pub(crate) fn racing(&self, player: u32) -> Option<u32> {
        self.running.iter().find(|(_, r)| r.players.contains(&player)).map(|(&id, _)| id)
    }

    /// The open challenge this player sent or was offered.
    fn open_of(&self, player: u32) -> Option<u32> {
        self.open.iter().find(|(_, o)| o.from == player || o.to == player).map(|(&id, _)| id)
    }

    /// A new number: from 1, counting up, never 0 (wraps past `u32::MAX` to 1 and skips one still in use).
    fn next(&mut self) -> u32 {
        loop {
            self.last = self.last.wrapping_add(1).max(1);
            if !self.open.contains_key(&self.last) && !self.running.contains_key(&self.last) {
                return self.last;
            }
        }
    }
}

impl Running {
    fn index(&self, player: u32) -> Option<usize> {
        self.players.iter().position(|&p| p == player)
    }
}

impl Hub {
    fn send_player(&mut self, player: u32, m: ServerMsg) {
        if let Some(c) = self.players.get(&player).map(|p| p.conn) {
            self.send(c, m);
        }
    }

    fn send_pair(&mut self, players: [u32; 2], m: ServerMsg) {
        for p in players {
            self.send_player(p, m.clone());
        }
    }

    /// Whether the player could start a challenge race now: free roam or its pause, in no race of its room, no
    /// challenge race, and no open challenge but `except`.
    fn challenge_free(&self, player: u32, except: Option<u32>) -> bool {
        let Some(p) = self.players.get(&player) else { return false };
        let room_race = self.rooms.get(&p.room).and_then(|r| r.race.as_ref()).is_some_and(|r| r.is_racing(player));
        let open = self.challenges.open_of(player).is_some_and(|id| Some(id) != except);
        p.activity.loadable() && !room_race && self.challenges.racing(player).is_none() && !open
    }

    fn takes_challenges(&self, player: u32) -> bool {
        self.cfg.challenges && self.players.get(&player).is_some_and(|p| p.features & features::CHALLENGES != 0)
    }

    pub(crate) fn challenge_msg(&mut self, cid: ConnId, pid: u32, room: &str, msg: ClientMsg, now: u64) {
        match msg {
            ClientMsg::Challenge { to, race } => self.challenge_ask(cid, pid, room, to, race, now),
            ClientMsg::ChallengeAnswer { challenge, accept } => self.challenge_answer(pid, challenge, accept, now),
            ClientMsg::ChallengeWithdraw { challenge } => self.challenge_withdraw(pid, challenge),
            _ => {}
        }
    }

    fn challenge_ask(&mut self, cid: ConnId, pid: u32, room: &str, to: u32, race: ChallengeRace, now: u64) {
        let refuse = |hub: &mut Hub, why| hub.send(cid, ServerMsg::Challenge(ChallengeEvent::Refused(why)));
        if !self.takes_challenges(pid) {
            return refuse(self, ChallengeRefusal::Off);
        }
        // Every challenge makes a popup for somebody else: it takes from the lobby's allowance.
        if !self.players.get_mut(&pid).is_some_and(|p| p.lobby.take(now)) {
            return refuse(self, ChallengeRefusal::TooFast);
        }
        if to == pid {
            return refuse(self, ChallengeRefusal::Yourself);
        }
        if !self.rooms.get(room).is_some_and(|r| r.players.contains(&to)) {
            return refuse(self, ChallengeRefusal::NoSuchPlayer);
        }
        if !self.takes_challenges(to) {
            return refuse(self, ChallengeRefusal::Off);
        }
        if !self.challenge_free(pid, None) {
            return refuse(self, ChallengeRefusal::Pending);
        }
        if !self.challenge_free(to, None) {
            return refuse(self, ChallengeRefusal::Busy);
        }
        if let Some(Err(e)) = self.cfg.tracks.as_ref().map(|t| t.check(&race.setup())) {
            return refuse(self, ChallengeRefusal::Race(e));
        }
        let id = self.challenges.next();
        let until_us = now.saturating_add(self.cfg.challenge_expiry_us);
        self.challenges.open.insert(id, Open { from: pid, to, room: room.to_string(), race, until_us });
        log::info!("challenge {id}: player {pid} challenges {to} in {room:?}");
        self.send(cid, ServerMsg::Challenge(ChallengeEvent::Sent { challenge: id, to, race }));
        self.send_player(to, ServerMsg::Challenge(ChallengeEvent::Offered { challenge: id, from: pid, race }));
    }

    /// The challenged player's answer. An answer to a challenge that is over (expired, withdrawn) or not its own is
    /// dropped: the challenge's end was sent already.
    fn challenge_answer(&mut self, pid: u32, id: u32, accept: bool, now: u64) {
        if !self.challenges.open.get(&id).is_some_and(|o| o.to == pid) {
            return;
        }
        let Some(o) = self.challenges.open.remove(&id) else { return };
        let pair = [o.from, o.to];
        if !accept {
            return self.send_pair(
                pair,
                ServerMsg::Challenge(ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::Declined }),
            );
        }
        // Both must still be free and together (a race may have started in between).
        let together = pair.iter().all(|p| self.players.get(p).is_some_and(|p| p.room == o.room));
        if !together || !pair.iter().all(|&p| self.challenge_free(p, Some(id))) {
            return self.send_pair(
                pair,
                ServerMsg::Challenge(ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::NoRace }),
            );
        }
        let setup = o.race.setup();
        let race = ActiveRace::new(setup, &pair, now.saturating_add(self.cfg.load_timeout_us));
        self.challenges.running.insert(id, Running { players: pair, race, sight: [Sight::default(); 2] });
        log::info!("challenge {id}: accepted, {setup:?}");
        self.send_pair(pair, ServerMsg::Challenge(ChallengeEvent::Accepted { challenge: id }));
        self.send_pair(pair, ServerMsg::Race(RaceEvent::Load { setup, racers: pair.to_vec() }));
    }

    fn challenge_withdraw(&mut self, pid: u32, id: u32) {
        if !self.challenges.open.get(&id).is_some_and(|o| o.from == pid) {
            return;
        }
        if let Some(o) = self.challenges.open.remove(&id) {
            self.send_pair(
                [o.from, o.to],
                ServerMsg::Challenge(ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::Withdrawn }),
            );
        }
    }

    /// The race messages of a player in a challenge race.
    pub(crate) fn challenge_race_msg(&mut self, cid: ConnId, pid: u32, msg: ClientMsg, now: u64) {
        let Some(id) = self.challenges.racing(pid) else { return };
        match msg {
            ClientMsg::RaceReady => {
                if let Some(r) = self.challenges.running.get_mut(&id) {
                    r.race.mark_ready(pid);
                }
            }
            ClientMsg::FinishReport(value) => {
                let Some(r) = self.challenges.running.get(&id) else { return };
                let (Some(go_at), true) = (r.race.go_at(), r.race.running()) else {
                    return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
                };
                let setup = r.race.setup();
                let (believable, need_m) = self.judge_finish(&setup, go_at, value, now);
                let room = self.players.get(&pid).map(|p| p.room.clone()).unwrap_or_default();
                if !believable {
                    if let Some(r) = self.challenges.running.get_mut(&id) {
                        r.race.flag(pid);
                    }
                    self.send(cid, ServerMsg::Error(ErrorCode::BadFinish));
                    self.flag_player(pid, &room, now);
                    return self.strike_conn(cid, now);
                }
                let Some(r) = self.challenges.running.get_mut(&id) else { return };
                let short = need_m.is_some_and(|need| r.race.live_watch(pid).is_some_and(|w| w.path_m() < need));
                if !r.race.mark_finished(pid, value, now) {
                    return;
                }
                if let Some(i) = r.index(pid) {
                    r.sight[i].ended_us = Some(now);
                }
                if short {
                    r.race.flag(pid);
                    self.flag_player(pid, &room, now);
                }
            }
            ClientMsg::DidNotFinish => {
                let Some(r) = self.challenges.running.get_mut(&id) else { return };
                if !r.race.mark_did_not_finish(pid, now) {
                    return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
                }
                if let Some(i) = r.index(pid) {
                    r.sight[i].ended_us = Some(now);
                }
            }
            _ => {}
        }
        self.advance_challenge(id, now);
    }

    /// A pose of a player in a challenge race: held against the plausibility checks and counted as seen while the
    /// race runs and the racer's race has not ended.
    pub(crate) fn challenge_pose(&mut self, pid: u32, pose: &Pose, now: u64) {
        let lim = Limits {
            max_speed_mps: self.cfg.max_speed_mps,
            slack_m: self.cfg.jump_slack_m,
            max_resets: self.cfg.max_resets,
        };
        let window = self.cfg.watch_window_us;
        let Some(id) = self.challenges.racing(pid) else { return };
        let Some(r) = self.challenges.running.get_mut(&id) else { return };
        let Some(i) = r.index(pid) else { return };
        let Some(w) = r.race.live_watch(pid) else { return };
        let violation = w.pose(pose, now, window, &lim);
        let s = &mut r.sight[i];
        s.poses += 1;
        s.first_us.get_or_insert(now);
        s.last_us = now;
        if let Some(why) = violation {
            r.race.flag(pid);
            log::info!("flag: player {pid} in challenge {id}: {why:?}");
            let room = self.players.get(&pid).map(|p| p.room.clone()).unwrap_or_default();
            self.flag_player(pid, &room, now);
        }
    }

    /// A player left (or dropped, or was removed): its open challenge ends, its challenge race goes on without it.
    pub(crate) fn challenge_player_gone(&mut self, pid: u32, now: u64) {
        if let Some(id) = self.challenges.open_of(pid) {
            if let Some(o) = self.challenges.open.remove(&id) {
                let other = if o.from == pid { o.to } else { o.from };
                self.send_player(
                    other,
                    ServerMsg::Challenge(ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::Left }),
                );
            }
        }
        if let Some(id) = self.challenges.racing(pid) {
            if let Some(r) = self.challenges.running.get_mut(&id) {
                r.race.mark_left(pid, now);
                if let Some(i) = r.index(pid) {
                    r.sight[i].ended_us.get_or_insert(now);
                }
            }
        }
    }

    /// Expires the challenges nobody answered in time and moves the challenge races on with the clock.
    pub(crate) fn challenge_tick(&mut self, now: u64) {
        let expired: Vec<u32> =
            self.challenges.open.iter().filter(|(_, o)| now >= o.until_us).map(|(&id, _)| id).collect();
        for id in expired {
            if let Some(o) = self.challenges.open.remove(&id) {
                self.send_pair(
                    [o.from, o.to],
                    ServerMsg::Challenge(ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::Expired }),
                );
            }
        }
        let ids: Vec<u32> = self.challenges.running.keys().copied().collect();
        for id in ids {
            self.advance_challenge(id, now);
        }
    }

    fn advance_challenge(&mut self, id: u32, now: u64) {
        let (countdown, straggler, race_max) =
            (self.cfg.countdown_us, self.cfg.straggler_timeout_us, self.cfg.race_max_us);
        let Some(players) = self.challenges.running.get(&id).map(|r| r.players) else { return };
        let present: Vec<u32> = players.iter().copied().filter(|p| self.players.contains_key(p)).collect();
        let Some(r) = self.challenges.running.get_mut(&id) else { return };
        let step = r.race.advance(now, &present, countdown, straggler, race_max);
        // A racer counted out by the race itself (not loaded, timed out) ended its race now.
        for (i, s) in r.sight.iter_mut().enumerate() {
            if s.ended_us.is_none() && !r.race.is_racing(players[i]) && r.race.running() {
                s.ended_us = Some(now);
            }
        }
        if step.aborted {
            self.challenges.running.remove(&id);
            self.send_pair(players, ServerMsg::Race(RaceEvent::Aborted));
            return self.send_pair(
                players,
                ServerMsg::Challenge(ChallengeEvent::Ended { challenge: id, why: ChallengeEnd::NoRace }),
            );
        }
        if let Some(go_at_us) = step.countdown {
            self.send_pair(players, ServerMsg::Race(RaceEvent::Countdown { go_at_us }));
        }
        if step.finished {
            let Some(r) = self.challenges.running.remove(&id) else { return };
            let entries = r.race.results();
            let verdict = self.challenge_verdict(&r, &entries, now);
            log::info!("challenge {id}: {verdict:?}");
            self.send_pair(players, ServerMsg::Race(RaceEvent::Results { setup: r.race.setup(), entries }));
            self.send_pair(players, ServerMsg::Challenge(ChallengeEvent::Result { challenge: id, verdict }));
        }
    }

    /// Whether the race's result counts: the server saw both cars race (each one's poses while the race ran: enough
    /// of them, over long enough, far enough), nobody's result is doubted, and somebody finished.
    fn challenge_verdict(&self, r: &Running, entries: &[ResultEntry], now: u64) -> ChallengeVerdict {
        let go_at = r.race.go_at().unwrap_or(now);
        let seen = |i: usize| {
            let s = &r.sight[i];
            let Some(first) = s.first_us else { return false };
            // The span asked for is the setting, or half of the racer's own race when that was shorter (a drag).
            let raced = s.ended_us.unwrap_or(now).saturating_sub(go_at);
            let span = self.cfg.challenge_seen_us.min(raced / 2);
            let path = r.race.racer_path_m(r.players[i]);
            s.poses >= self.cfg.challenge_seen_poses
                && s.last_us.saturating_sub(first) >= span
                && path >= f64::from(self.cfg.challenge_seen_m)
        };
        if !(seen(0) && seen(1)) {
            return ChallengeVerdict::NotCounted(NotCounted::NotSeen);
        }
        if r.players.iter().any(|&p| r.race.flagged(p)) || entries.iter().any(|e| e.flagged) {
            return ChallengeVerdict::NotCounted(NotCounted::Flagged);
        }
        match entries.iter().find(|e| e.status == FinishStatus::Finished) {
            Some(e) => ChallengeVerdict::Won { winner: e.player },
            None => ChallengeVerdict::NotCounted(NotCounted::NoFinish),
        }
    }

    /// The challenge race a player is in, as its two players (tests and logs).
    pub fn challenge_race_of(&self, player: u32) -> Option<(u32, [u32; 2])> {
        let id = self.challenges.racing(player)?;
        Some((id, self.challenges.running[&id].players))
    }

    /// Open challenges (tests and logs).
    pub fn open_challenges(&self) -> usize {
        self.challenges.open.len()
    }
}
