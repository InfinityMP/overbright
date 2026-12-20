//! The race flow of a room, for every mode: host picks, everybody loads, a server-timed countdown, finish reports
//! (a time or a score, as the mode says), results.
//!
//! The server does not run the race: each client drives itself (ghost sync). The server only decides who takes part,
//! when "go" is, which reported times it believes, and the order.

use crate::hub::{ConnId, Hub};
use crate::plausible::Watch;
use ob_net_proto::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Finished { value: RaceValue },
    TimedOut,
    Left,
    /// The racer's own game reported that its race ended without a finish.
    DidNotFinish,
}

#[derive(Clone, Debug)]
struct Racer {
    player: u32,
    ready: bool,
    /// The outcome and when it was decided (server microseconds; ties and the order of non-finishers).
    outcome: Option<(Outcome, u64)>,
    /// The server doubts this racer's positions or finish (#724); shown in the results.
    flagged: bool,
    watch: Watch,
    /// The outcome came from the previous host (#720) and its owner has not confirmed it since: the owner's own report
    /// replaces it (flagged where it differs), and a finish nobody confirmed is flagged in the results.
    carried: bool,
}

#[derive(Clone, Copy, Debug)]
enum Stage {
    Loading { deadline: u64 },
    Countdown { go_at: u64 },
    Running { go_at: u64, first_finish: Option<u64> },
}

#[derive(Clone, Debug)]
pub(crate) struct ActiveRace {
    setup: RaceSetup,
    stage: Stage,
    racers: Vec<Racer>,
    /// Set on the successor's server (#720): until then racers that are not back are waited for, and the finishes it was
    /// told of are waited to be confirmed by their owners.
    carry_until: Option<u64>,
}

impl ActiveRace {
    pub fn is_racing(&self, player: u32) -> bool {
        self.racers.iter().any(|r| r.player == player && r.outcome.is_none())
    }

    /// A racer's lobby state (`None`: not in this race): loading until its game loaded the race, then racing, and
    /// looking at the results once its race ended.
    pub fn lobby_state(&self, player: u32) -> Option<LobbyState> {
        let r = self.racers.iter().find(|r| r.player == player)?;
        Some(match (r.outcome, self.stage) {
            (Some(_), _) => LobbyState::Results,
            (None, Stage::Loading { .. }) if !r.ready => LobbyState::Loading,
            (None, _) => LobbyState::Racing,
        })
    }

    pub fn phase(&self) -> RacePhase {
        match self.stage {
            Stage::Loading { .. } => RacePhase::Loading { setup: self.setup },
            Stage::Countdown { go_at } => RacePhase::Countdown { setup: self.setup, go_at_us: go_at },
            Stage::Running { go_at, .. } => RacePhase::Running { setup: self.setup, go_at_us: go_at },
        }
    }

    fn racer(&mut self, player: u32) -> Option<&mut Racer> {
        self.racers.iter_mut().find(|r| r.player == player)
    }

    /// A new race loading `setup` for `players` until `deadline` (a room's, or a player challenge's, #778).
    pub(crate) fn new(setup: RaceSetup, players: &[u32], deadline: u64) -> Self {
        let racers = players
            .iter()
            .map(|&p| Racer { player: p, ready: false, outcome: None, flagged: false, watch: Watch::default(), carried: false })
            .collect();
        ActiveRace { setup, stage: Stage::Loading { deadline }, racers, carry_until: None }
    }

    pub(crate) fn setup(&self) -> RaceSetup {
        self.setup
    }

    /// The green, once the countdown has one.
    pub(crate) fn go_at(&self) -> Option<u64> {
        match self.stage {
            Stage::Loading { .. } => None,
            Stage::Countdown { go_at } | Stage::Running { go_at, .. } => Some(go_at),
        }
    }

    pub(crate) fn running(&self) -> bool {
        matches!(self.stage, Stage::Running { .. })
    }

    /// The racer's checked positions while the race runs, until its race ended (`None`: not racing now).
    pub(crate) fn live_watch(&mut self, player: u32) -> Option<&mut Watch> {
        let running = self.running();
        self.racer(player).filter(|r| running && r.outcome.is_none()).map(|r| &mut r.watch)
    }

    /// The metres of checked positions of this racer so far.
    pub(crate) fn racer_path_m(&self, player: u32) -> f64 {
        self.racers.iter().find(|r| r.player == player).map_or(0.0, |r| r.watch.path_m())
    }

    /// Whether this racer's result is doubted.
    pub(crate) fn flagged(&self, player: u32) -> bool {
        self.racers.iter().any(|r| r.player == player && r.flagged)
    }

    pub(crate) fn flag(&mut self, player: u32) {
        if let Some(r) = self.racer(player) {
            r.flagged = true;
        }
    }

    /// The racer loaded the race (while it loads).
    pub(crate) fn mark_ready(&mut self, player: u32) {
        if let (Stage::Loading { .. }, Some(r)) = (self.stage, self.racers.iter_mut().find(|r| r.player == player)) {
            r.ready = true;
        }
    }

    /// The racer is out of the race (left or dropped), unless its race already ended.
    pub(crate) fn mark_left(&mut self, player: u32, now: u64) {
        if let Some(r) = self.racer(player).filter(|r| r.outcome.is_none()) {
            r.outcome = Some((Outcome::Left, now));
        }
    }

    /// A believable finish of a racer still in the race; `false` when it had an outcome already.
    pub(crate) fn mark_finished(&mut self, player: u32, value: RaceValue, now: u64) -> bool {
        let Some(r) = self.racer(player).filter(|r| r.outcome.is_none()) else { return false };
        r.outcome = Some((Outcome::Finished { value }, now));
        if let Stage::Running { first_finish, .. } = &mut self.stage {
            first_finish.get_or_insert(now);
        }
        true
    }

    /// The racer's own "did not finish", from the countdown on; `false` when it does not apply.
    pub(crate) fn mark_did_not_finish(&mut self, player: u32, now: u64) -> bool {
        if !matches!(self.stage, Stage::Countdown { .. } | Stage::Running { .. }) {
            return false;
        }
        let Some(r) = self.racer(player).filter(|r| r.outcome.is_none()) else { return false };
        r.outcome = Some((Outcome::DidNotFinish, now));
        true
    }

    /// The final order (see [`results`]).
    pub(crate) fn results(&self) -> Vec<ResultEntry> {
        results(self)
    }

    /// Moves the race on with the clock: the load's end, the green, the finish or the time-out. `present`: the
    /// racers still connected (only a carried race waits for the others).
    pub(crate) fn advance(&mut self, now: u64, present: &[u32], countdown: u64, straggler: u64, race_max: u64) -> Advance {
        let race = self;
        let mut step = Advance::default();
        // The successor's wait for racers that have not come back is over (#720): they are out of the race.
        if race.carry_until.is_some_and(|u| now >= u) {
            race.carry_until = None;
            for r in race.racers.iter_mut().filter(|r| r.outcome.is_none() && !present.contains(&r.player)) {
                r.outcome = Some((Outcome::Left, now));
                step.changed = true;
            }
        }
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
                        step.countdown = Some(go_at);
                    } else {
                        step.aborted = true;
                    }
                    step.changed = true;
                }
            }
            Stage::Countdown { go_at } => {
                if race.racers.iter().all(|r| r.outcome.is_some()) {
                    // Everybody out before the green: results when somebody reported a false start, else nothing
                    // to show (all left).
                    if race.racers.iter().any(|r| matches!(r.outcome, Some((Outcome::DidNotFinish, _)))) {
                        step.finished = true;
                    } else {
                        step.aborted = true;
                    }
                } else if now >= go_at {
                    race.stage = Stage::Running { go_at, first_finish: None };
                    step.changed = true;
                }
            }
            Stage::Running { go_at, first_finish } => {
                // On the successor's server the results wait (a while) for the racers that are back to confirm the
                // finishes they are down with (#720).
                let waiting = race.carry_until.is_some_and(|u| now < u)
                    && race.racers.iter().any(|r| {
                        r.carried && matches!(r.outcome, Some((Outcome::Finished { .. }, _))) && present.contains(&r.player)
                    });
                let open = waiting || race.racers.iter().any(|r| r.outcome.is_none());
                if !open {
                    step.finished = true;
                } else if first_finish.is_some_and(|t| now >= t + straggler) || now >= go_at + race_max {
                    for r in race.racers.iter_mut().filter(|r| r.outcome.is_none()) {
                        r.outcome = Some((Outcome::TimedOut, now));
                    }
                    step.finished = true;
                }
            }
        }
        step
    }
}

/// What [`ActiveRace::advance`] did.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Advance {
    /// Something a room state shows changed.
    pub changed: bool,
    /// The countdown started: the green is at this server time.
    pub countdown: Option<u64>,
    /// The race is over: results.
    pub finished: bool,
    /// The race is over without results (nobody loaded, everybody left before the green).
    pub aborted: bool,
}

impl ActiveRace {
    /// The race as its successor needs it (#720); `flags` says how many flags a player holds, `host` is the room's
    /// host, `now` this server's clock.
    pub(crate) fn to_carry(&self, host: u32, flags: impl Fn(u32) -> u32, now: u64) -> RaceCarry {
        let stage = match self.stage {
            Stage::Loading { deadline } => CarryStage::Loading { deadline_us: deadline },
            Stage::Countdown { go_at } => CarryStage::Countdown { go_at_us: go_at },
            Stage::Running { go_at, first_finish } => CarryStage::Running { go_at_us: go_at, first_finish_us: first_finish },
        };
        let racers = self
            .racers
            .iter()
            .map(|r| CarryRacer {
                player: r.player,
                ready: r.ready,
                outcome: r.outcome.map(|(o, at)| match o {
                    Outcome::Finished { value } => CarryOutcome::Finished { value, at_us: at },
                    Outcome::TimedOut => CarryOutcome::TimedOut { at_us: at },
                    Outcome::Left => CarryOutcome::Left { at_us: at },
                    Outcome::DidNotFinish => CarryOutcome::DidNotFinish { at_us: at },
                }),
                flagged: r.flagged,
                flags: flags(r.player),
                watch: r.watch.carry(),
            })
            .collect();
        RaceCarry { setup: self.setup, stage, host, server_us: now, racers }
    }

    /// The race on the successor's server (#720). Times are on the previous host's clock, which this server's clock
    /// goes on from. The host's own car is not driven any more: it did not finish, unless it was down as finished,
    /// and then the finish is only the previous host's word. Waits are given a fresh start (the outage must not use
    /// up what the others are owed): the loading deadline and the stragglers' time-out run from `now` at the earliest.
    pub(crate) fn from_carry(c: &RaceCarry, now: u64, grace_us: u64) -> Self {
        let stage = match c.stage {
            CarryStage::Loading { deadline_us } => Stage::Loading { deadline: deadline_us.max(now + grace_us) },
            CarryStage::Countdown { go_at_us } => Stage::Countdown { go_at: go_at_us },
            CarryStage::Running { go_at_us, first_finish_us } => {
                Stage::Running { go_at: go_at_us, first_finish: first_finish_us.map(|t| t.max(now)) }
            }
        };
        let racers = c
            .racers
            .iter()
            .map(|r| {
                let outcome = r.outcome.map(|o| match o {
                    CarryOutcome::Finished { value, at_us } => (Outcome::Finished { value }, at_us),
                    CarryOutcome::TimedOut { at_us } => (Outcome::TimedOut, at_us),
                    CarryOutcome::Left { at_us } => (Outcome::Left, at_us),
                    CarryOutcome::DidNotFinish { at_us } => (Outcome::DidNotFinish, at_us),
                });
                let outcome = match outcome {
                    None if r.player == c.host => Some((Outcome::Left, now)),
                    o => o,
                };
                Racer {
                    player: r.player,
                    ready: r.ready,
                    carried: outcome.is_some(),
                    outcome,
                    flagged: r.flagged,
                    watch: r.watch.as_ref().map(Watch::carried).unwrap_or_default(),
                }
            })
            .collect();
        ActiveRace { setup: c.setup, stage, racers, carry_until: Some(now + grace_us) }
    }
}

impl Hub {
    /// Whether this server can run the picked race: laps only where the mode laps, and, where it has the track data,
    /// a known track and the reverse option only on tracks that run both ways.
    fn setup_allowed(&self, setup: &RaceSetup) -> bool {
        if setup.laps != 1 && !setup.mode.lapped() {
            return false;
        }
        self.cfg.tracks.as_ref().is_none_or(|t| t.check(setup).is_ok())
    }

    /// The host's pick. `event`: the host's career event the race is (#787), told to the room right after the load.
    pub(crate) fn pick_race(&mut self, cid: ConnId, pid: u32, room: &str, setup: RaceSetup, event: Option<u32>, now: u64) {
        let Some(r) = self.rooms.get(room) else { return };
        if r.host != pid {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotHost));
        }
        if r.race.is_some() {
            return self.send(cid, ServerMsg::Error(ErrorCode::RaceBusy));
        }
        if !self.setup_allowed(&setup) {
            return self.send(cid, ServerMsg::Error(ErrorCode::BadRace));
        }
        let Some(r) = self.rooms.get(room) else { return };
        let players = r.players.clone();
        self.start_race(room, setup, event, players, now);
    }

    /// Loads `setup` for `players` (the host's pick, or the lobby's Start when its countdown ran out). A player that is
    /// busy (not in free roam or its pause, #767) is not loaded: the room hears that it sits the race out right after
    /// the load. With nobody left to load there is no race; the room still hears who sat out.
    pub(crate) fn start_race(&mut self, room: &str, setup: RaceSetup, event: Option<u32>, players: Vec<u32>, now: u64) {
        let (players, out) = self.sit_out_busy(&players);
        if players.is_empty() {
            self.send_sat_out(room, &out);
            return self.send_room(room);
        }
        let racers: Vec<Racer> = players.iter().map(|&p| Racer { player: p, ready: false, outcome: None, flagged: false, watch: Watch::default(), carried: false }).collect();
        let ids: Vec<u32> = racers.iter().map(|r| r.player).collect();
        // Everybody marks ready again for the next race.
        for p in &ids {
            if let Some(p) = self.players.get_mut(p) {
                p.ready = false;
                p.results = false;
            }
        }
        let deadline = now + self.cfg.load_timeout_us;
        if let Some(r) = self.rooms.get_mut(room) {
            r.race = Some(ActiveRace { setup, stage: Stage::Loading { deadline }, racers, carry_until: None });
        }
        self.send_to_room(room, ServerMsg::Race(RaceEvent::Load { setup, racers: ids }));
        // A career event of the host's (#787): the room hears its hash right after the load. The server keeps nothing
        // of it: each game works out for itself what it means for its own save.
        if let Some(event) = event {
            self.send_to_room(room, ServerMsg::Race(RaceEvent::CareerEvent { event }));
        }
        self.send_sat_out(room, &out);
        self.send_room(room);
    }

    pub(crate) fn race_ready(&mut self, cid: ConnId, pid: u32, room: &str, now: u64) {
        let Some(race) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()) else {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        };
        match (race.stage, race.racer(pid)) {
            (Stage::Loading { .. }, Some(r)) => r.ready = true,
            // A racer the previous host had down as gone says it is still in the race (#720): its game answers the
            // room's race again after reconnecting.
            (_, Some(r)) if r.carried && matches!(r.outcome, Some((Outcome::Left, _))) => {
                r.outcome = None;
                r.carried = false;
                r.ready = true;
            }
            _ => {}
        }
        self.advance_room(room, now);
    }

    /// Whether a finish report can be true for a race of `setup` whose green was at `go_at` (the first part), and the
    /// metres the racer's checked positions must hold for a time finish where the server has the track (the second).
    pub(crate) fn judge_finish(&self, setup: &RaceSetup, go_at: u64, value: RaceValue, now: u64) -> (bool, Option<f64>) {
        let (min_ms, tol, drift) = (self.cfg.min_race_ms, self.cfg.finish_tolerance_ms, self.cfg.finish_drift_permille);
        let score_rate = self.cfg.max_score_per_s;
        let floor_ms = self.cfg.tracks.as_ref().and_then(|t| t.min_race_ms(setup)).unwrap_or(0).max(min_ms);
        let elapsed_ms = now.saturating_sub(go_at) / 1000;
        // The report must be the kind the mode ranks by. A time cannot be shorter than the shortest race (the first
        // check, everywhere: `min_race_ms`; the second only where the server has the track's data: laps times the
        // track's minimum lap time), nor reach beyond what has passed since go. Only the server's own clock is read:
        // its go time and the moment this report arrived. The client's wall clock never enters (the report is a
        // duration), and the allowance (a fixed part for the start offset and the network, a part per thousand for a
        // fast client clock) keeps an honest client with a drifting clock from a strike.
        let believable = match (setup.mode.scoring(), value) {
            (Scoring::Time, RaceValue::Time(t)) => finish_believable(t, elapsed_ms, floor_ms, tol, drift),
            (Scoring::Score, RaceValue::Score(s)) => score_believable(s, elapsed_ms, score_rate, tol, drift),
            _ => false,
        };
        // With the track's length: a time finish must be backed by ground covered in the positions (inferred: half
        // of laps times the route length; the finish still counts, flagged).
        let need_m = match (&self.cfg.tracks, value) {
            (Some(t), RaceValue::Time(_)) => t.0.get(&setup.track).map(|r| {
                f64::from(r.length_m) * f64::from(setup.laps) * f64::from(self.cfg.progress_permille) / 1000.0
            }),
            _ => None,
        };
        (believable, need_m)
    }

    pub(crate) fn finish_report(&mut self, cid: ConnId, pid: u32, room: &str, value: RaceValue, now: u64) {
        let Some(race) = self.rooms.get(room).and_then(|r| r.race.as_ref()) else {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        };
        let Stage::Running { go_at, .. } = race.stage else {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        };
        let setup = race.setup;
        let (believable, need_m) = self.judge_finish(&setup, go_at, value, now);
        if !believable {
            self.send(cid, ServerMsg::Error(ErrorCode::BadFinish));
            self.flag_player(pid, room, now);
            return self.strike_conn(cid, now);
        }
        let Some(race) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()) else { return };
        let Some(r) = race.racer(pid) else { return };
        // An outcome the previous host reported is the successor's word, not the racer's: the racer's own report after
        // it came back settles it. The same value confirms it; another replaces it and flags the result (#720).
        let mut disputed = false;
        match r.outcome {
            Some(_) if !r.carried => return, // reported already
            Some((Outcome::Finished { value: old }, _)) if r.carried && old == value => {
                r.carried = false;
                self.advance_room(room, now);
                return self.send_room_if_exists(room);
            }
            Some(_) => {
                log::info!("carried outcome of player {pid} in {room} replaced by its own report");
                disputed = true;
                r.carried = false;
            }
            None => {}
        }
        let short = need_m.is_some_and(|need| r.watch.path_m() < need);
        r.outcome = Some((Outcome::Finished { value }, now));
        if disputed {
            r.flagged = true;
        }
        if let Stage::Running { first_finish, .. } = &mut race.stage {
            first_finish.get_or_insert(now);
        }
        if short {
            self.flag_player(pid, room, now);
        }
        self.advance_room(room, now);
        self.send_room_if_exists(room);
    }

    /// A racer says its race ended without a finish (a blown engine, a false start): the result line reads "did not
    /// finish", in the order the reports came after the finishers. From the countdown on (a false start is a report before the green), once per racer.
    pub(crate) fn did_not_finish(&mut self, cid: ConnId, pid: u32, room: &str, now: u64) {
        let Some(race) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()) else {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        };
        // From the countdown on: a false start is a report before the green.
        if !matches!(race.stage, Stage::Countdown { .. } | Stage::Running { .. }) {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoRace));
        }
        let Some(r) = race.racer(pid) else { return };
        if r.outcome.is_some() {
            return; // reported already
        }
        r.outcome = Some((Outcome::DidNotFinish, now));
        self.advance_room(room, now);
        self.send_room_if_exists(room);
    }

    fn send_room_if_exists(&mut self, room: &str) {
        if self.rooms.contains_key(room) {
            self.send_room(room);
        }
    }

    /// Holds a pose a racer sent against the checks, while the race runs.
    pub(crate) fn watch_pose(&mut self, pid: u32, pose: &Pose, now: u64) {
        // The player's car's own top speed when the server has the car table (#760).
        let lim = self.pose_limits(pid);
        let window = self.cfg.watch_window_us;
        // A player in a challenge race (#778) is watched there.
        if self.challenges.racing(pid).is_some() {
            return self.challenge_pose(pid, pose, now);
        }
        let Some(room) = self.players.get(&pid).map(|p| p.room.clone()) else { return };
        let Some(race) = self.rooms.get_mut(&room).and_then(|r| r.race.as_mut()) else { return };
        if !matches!(race.stage, Stage::Running { .. }) {
            return;
        }
        let Some(r) = race.racer(pid) else { return };
        if r.outcome.is_some() {
            return;
        }
        if let Some(why) = r.watch.pose(pose, now, window, &lim) {
            log::info!("flag: player {pid} in {room}: {why:?}");
            self.flag_player(pid, &room, now);
        }
    }

    /// Marks the player's result flagged and counts it; repeated flags take the player out of the room (no ban: the
    /// host can let it back in).
    pub(crate) fn flag_player(&mut self, pid: u32, room: &str, now: u64) {
        if let Some(r) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()).and_then(|r| r.racer(pid)) {
            r.flagged = true;
        }
        let (max, cooldown) = (self.cfg.max_flags, self.cfg.flag_cooldown_us);
        let Some(p) = self.players.get_mut(&pid) else { return };
        if p.flags > 0 && now.saturating_sub(p.last_flag_us) < cooldown {
            return;
        }
        p.flags += 1;
        p.last_flag_us = now;
        if p.flags < max {
            return;
        }
        let (cid, name) = (p.conn, p.profile.name.to_lowercase());
        self.send(cid, ServerMsg::Removed(RemovedReason::Flagged));
        if let Some(r) = self.rooms.get_mut(room) {
            r.barred.push((name, cid));
        }
        self.remove_player(pid, now, false);
        self.greeted_again(cid);
        self.send_barred(room);
    }

    pub(crate) fn send_barred(&mut self, room: &str) {
        let Some(r) = self.rooms.get(room) else { return };
        let names: Vec<String> = r.barred.iter().map(|(n, _)| n.clone()).collect();
        let Some(host) = self.players.get(&r.host).map(|p| p.conn) else { return };
        self.send(host, ServerMsg::Barred { names });
        self.send_roster(room);
    }

    /// The host lets a removed player join again.
    pub(crate) fn let_rejoin(&mut self, cid: ConnId, pid: u32, room: &str, name: &str) {
        let Some(r) = self.rooms.get_mut(room) else { return };
        if r.host != pid {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotHost));
        }
        let lower = name.to_lowercase();
        r.barred.retain(|(n, _)| *n != lower);
        self.send_barred(room);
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
        let present: Vec<u32> = self.rooms.get(room).map(|r| r.players.clone()).unwrap_or_default();
        let Some(race) = self.rooms.get_mut(room).and_then(|r| r.race.as_mut()) else { return };
        let setup = race.setup;
        let step = race.advance(now, &present, countdown, straggler, race_max);
        if step.aborted {
            return self.end_race(room, None);
        }
        if let Some(go_at_us) = step.countdown {
            self.send_to_room(room, ServerMsg::Race(RaceEvent::Countdown { go_at_us }));
        }
        if step.finished {
            let entries = self.rooms.get(room).and_then(|r| r.race.as_ref()).map(results).unwrap_or_default();
            return self.end_race(room, Some((setup, entries)));
        }
        if step.changed {
            self.send_room_if_exists(room);
        }
    }

    /// Ends the race: results (or an abort notice) to the room, the room is idle again.
    fn end_race(&mut self, room: &str, results: Option<(RaceSetup, Vec<ResultEntry>)>) {
        let racers: Vec<u32> = self
            .rooms
            .get_mut(room)
            .and_then(|r| r.race.take())
            .map(|x| x.racers.iter().map(|r| r.player).collect())
            .unwrap_or_default();
        // The lobby's round is over: the racers look at the results (or, after an abort, are back in the room). Their
        // ready marks were taken back at the load; one a racer set again after its own race ended stands.
        for p in racers {
            if let Some(p) = self.players.get_mut(&p) {
                p.results = results.is_some() && !p.ready;
            }
        }
        let ev = match results {
            Some((setup, entries)) => RaceEvent::Results { setup, entries },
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

/// Whether a reported drift score can be true when `elapsed_ms` have passed on the server since the go time: the score
/// grows at most `rate_per_s` points a second from the go, over the time since go plus the same start offset
/// (`tol_ms`) and the part per thousand for a fast client clock that a time gets. The server's own clock is the only
/// one read.
pub(crate) fn score_believable(score: u32, elapsed_ms: u64, rate_per_s: u32, tol_ms: u32, drift_permille: u32) -> bool {
    let ms = elapsed_ms
        .saturating_add(u64::from(tol_ms))
        .saturating_add(elapsed_ms.saturating_mul(u64::from(drift_permille)) / 1000);
    u64::from(score) <= u64::from(rate_per_s).saturating_mul(ms) / 1000
}

/// The final order: finishers by time (lowest first) or by score (highest first), the earlier report first on a tie,
/// then the others in the order they dropped.
fn results(race: &ActiveRace) -> Vec<ResultEntry> {
    let mut fin: Vec<(u64, u64, u32, RaceValue)> = Vec::new(); // (rank key, when, player, value)
    let mut rest: Vec<(u64, u32, FinishStatus)> = Vec::new();
    for r in &race.racers {
        match r.outcome {
            Some((Outcome::Finished { value }, at)) => {
                let key = match value {
                    RaceValue::Time(t) => u64::from(t),
                    RaceValue::Score(s) => u64::from(u32::MAX - s),
                };
                debug_assert!((race.setup.mode.scoring() == Scoring::Score) == matches!(value, RaceValue::Score(_)));
                fin.push((key, at, r.player, value));
            }
            Some((Outcome::TimedOut, at)) => rest.push((at, r.player, FinishStatus::TimedOut)),
            Some((Outcome::Left, at)) => rest.push((at, r.player, FinishStatus::Left)),
            Some((Outcome::DidNotFinish, at)) => rest.push((at, r.player, FinishStatus::DidNotFinish)),
            None => {}
        }
    }
    fin.sort_by_key(|&(key, at, player, _)| (key, at, player));
    rest.sort_by_key(|&(at, player, _)| (at, player));
    // A finish the successor was told of and its owner never confirmed is doubted (#720).
    let unconfirmed = |r: &Racer| r.carried && matches!(r.outcome, Some((Outcome::Finished { .. }, _)));
    let flagged: Vec<u32> = race.racers.iter().filter(|r| r.flagged || unconfirmed(r)).map(|r| r.player).collect();
    let mut out = Vec::new();
    for (i, (_, _, player, value)) in fin.into_iter().enumerate() {
        out.push(ResultEntry {
            player,
            place: (i + 1).min(255) as u8,
            status: FinishStatus::Finished,
            value: Some(value),
            flagged: flagged.contains(&player),
        });
    }
    let base = out.len();
    for (i, (_, player, status)) in rest.into_iter().enumerate() {
        out.push(ResultEntry {
            player,
            place: (base + i + 1).min(255) as u8,
            status,
            value: None,
            flagged: flagged.contains(&player),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{finish_believable as ok, score_believable};

    #[test]
    fn a_score_may_grow_at_the_rate_and_not_faster() {
        // 100 points a second; 60 s since go, 2.5 s fixed, 2 % = 1.2 s: 63.7 s of growth.
        assert!(score_believable(6370, 60_000, 100, 2500, 20));
        assert!(!score_believable(6371, 60_000, 100, 2500, 20));
        // At the go only the start offset counts; a zero score is always believable; no overflow.
        assert!(score_believable(250, 0, 100, 2500, 20) && !score_believable(251, 0, 100, 2500, 20));
        assert!(score_believable(0, 0, 0, 0, 0));
        assert!(!score_believable(u32::MAX, 0, 100, 2500, 20) && score_believable(u32::MAX, u64::MAX, 100, 2500, 20));
    }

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
