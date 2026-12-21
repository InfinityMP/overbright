//! The admin sessions' live updates (#1079 L4): which topics each session wants, the players' and sessions' changes
//! found by comparing the hub's rows with the last ones seen, and a queue per session that is coalesced and flushed at
//! most [`limits::EVENTS_PER_SEC`] times a second.
//!
//! The hub never waits on an admin connection: every update is handed over with `try_send`. A session whose queue is
//! full (a slow reader) loses the updates that do not fit; they are counted and the session gets `Missed(n)` as soon
//! as there is room again, before anything newer ("read the lists again").
//!
//! Coalescing: within one flush a player's changes become its newest row (or `Left`), a session's its newest row (or
//! `SessionEnded`), and health its newest numbers. Audit lines and reports are not merged (each is its own record);
//! more than [`PENDING_LINES`] of them between two flushes drop the oldest and count them as missed.
//!
//! `Joined` is sent when a player comes or its name, key, session, activity, flags, strikes or mute change, and
//! `Session` when a session starts or its name, players, capacity, state, mode or track change. The numbers that move
//! all the time (a player's ping and traffic, a session's age) are read with `Players` and `Sessions`. A session that
//! subscribes gets changes from then on: it reads the lists once after `Subscribe`.

use super::AdminCaller;
use ob_net_proto::admin::*;
use std::collections::{BTreeMap, HashMap};
use tokio::sync::mpsc;

/// Audit lines and reports a session may have waiting between two flushes; more drop the oldest.
pub const PENDING_LINES: usize = 64;

/// Updates a session's writer may hold (the frames not yet written to its socket).
pub const EVENT_QUEUE: usize = 256;

/// The time between two flushes, µs.
pub const FLUSH_US: u64 = 1_000_000 / limits::EVENTS_PER_SEC as u64;

#[derive(Default)]
struct Pending {
    health: Option<Health>,
    players: BTreeMap<u64, Option<PlayerRow>>,
    sessions: Vec<(SessionId, Option<SessionRow>)>,
    lines: std::collections::VecDeque<AdminEvent>,
    /// Lines dropped since the last flush.
    dropped: u32,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.health.is_none() && self.players.is_empty() && self.sessions.is_empty() && self.lines.is_empty()
    }

    fn line(&mut self, e: AdminEvent) {
        if self.lines.len() >= PENDING_LINES {
            self.lines.pop_front();
            self.dropped = self.dropped.saturating_add(1);
        }
        self.lines.push_back(e);
    }

    fn session(&mut self, id: SessionId, row: Option<SessionRow>) {
        match self.sessions.iter_mut().find(|(s, _)| *s == id) {
            Some(slot) => slot.1 = row,
            None => self.sessions.push((id, row)),
        }
    }

    /// The updates in the order they are sent: sessions, players, audit lines and reports, health.
    fn take(&mut self) -> Vec<AdminEvent> {
        let mut v = Vec::new();
        for (id, row) in self.sessions.drain(..) {
            v.push(match row {
                Some(r) => AdminEvent::Session(r),
                None => AdminEvent::SessionEnded(id),
            });
        }
        for (conn, row) in std::mem::take(&mut self.players) {
            v.push(match row {
                Some(r) => AdminEvent::Joined(r),
                None => AdminEvent::Left { conn },
            });
        }
        v.extend(self.lines.drain(..));
        v.extend(self.health.take().map(AdminEvent::Health));
        v
    }
}

/// One open admin session as the hub's loop sees it.
pub struct Sub {
    pub caller: AdminCaller,
    topics: u8,
    tx: mpsc::Sender<AdminEvent>,
    pending: Pending,
    /// Updates lost to a full queue and not yet told.
    missed: u32,
}

impl Sub {
    pub fn topics(&self) -> u8 {
        self.topics
    }
}

/// A player row without the numbers that move all the time.
fn player_key(r: &PlayerRow) -> PlayerRow {
    PlayerRow { rtt_ms: 0, kbps_in: 0, ..r.clone() }
}

fn session_key(r: &SessionRow) -> SessionRow {
    SessionRow { age_s: 0, ..r.clone() }
}

/// The open admin sessions and the rows their live updates are found against.
#[derive(Default)]
pub struct Live {
    subs: HashMap<u64, Sub>,
    /// The players and sessions as last compared; None: nobody wants them (taken afresh when someone does).
    seen: Option<(BTreeMap<u64, PlayerRow>, HashMap<SessionId, SessionRow>)>,
    next_flush: u64,
}

impl Live {
    pub fn open(&mut self, sid: u64, caller: AdminCaller, tx: mpsc::Sender<AdminEvent>) {
        self.subs.insert(sid, Sub { caller, topics: 0, tx, pending: Pending::default(), missed: 0 });
    }

    pub fn close(&mut self, sid: u64) -> Option<Sub> {
        self.subs.remove(&sid)
    }

    pub fn get(&self, sid: u64) -> Option<&Sub> {
        self.subs.get(&sid)
    }

    pub fn len(&self) -> usize {
        self.subs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.subs.is_empty()
    }

    /// The session's topics from now on (`Subscribe` replaces them; 0: none).
    pub fn subscribe(&mut self, sid: u64, topics: u8) {
        if let Some(s) = self.subs.get_mut(&sid) {
            s.topics = topics & topics::ALL;
            if topics & topics::PLAYERS == 0 {
                s.pending.players.clear();
            }
            if topics & topics::SESSIONS == 0 {
                s.pending.sessions.clear();
            }
        }
    }

    fn any(&self, bit: u8) -> bool {
        self.subs.values().any(|s| s.topics & bit != 0)
    }

    /// Whether a session wants health numbers, or player or session changes (so the rows are worth reading).
    pub fn wants_health(&self) -> bool {
        self.any(topics::HEALTH)
    }

    pub fn wants_rows(&self) -> bool {
        self.any(topics::PLAYERS | topics::SESSIONS)
    }

    /// The hub's own updates (`Hub::take_admin_events`): audit lines of actions and kept reports.
    pub fn push(&mut self, events: Vec<AdminEvent>) {
        for e in events {
            let bit = match e {
                AdminEvent::Action(_) => topics::MODERATION,
                AdminEvent::Report(_) => topics::REPORTS,
                AdminEvent::Health(_) => topics::HEALTH,
                AdminEvent::Joined(_) | AdminEvent::Left { .. } => topics::PLAYERS,
                AdminEvent::Session(_) | AdminEvent::SessionEnded(_) => topics::SESSIONS,
                AdminEvent::Missed(_) => continue,
            };
            for s in self.subs.values_mut().filter(|s| s.topics & bit != 0) {
                s.pending.line(e.clone());
            }
        }
    }

    /// Compares the hub's rows now with the last ones and queues the changes for the sessions that want them. The
    /// first comparison after nobody wanted them only takes the rows (the sessions read the lists themselves).
    pub fn rows(&mut self, players: Vec<PlayerRow>, sessions: Vec<SessionRow>) {
        if !self.wants_rows() {
            self.seen = None;
            return;
        }
        let players: BTreeMap<u64, PlayerRow> = players.into_iter().map(|r| (r.conn, r)).collect();
        let sessions: HashMap<SessionId, SessionRow> = sessions.into_iter().map(|r| (r.id, r)).collect();
        let Some((old_p, old_s)) = self.seen.replace((players, sessions)) else { return };
        let (new_p, new_s) = self.seen.as_ref().expect("just set");
        let mut p_changes: Vec<(u64, Option<PlayerRow>)> = Vec::new();
        for (conn, r) in new_p {
            if old_p.get(conn).is_none_or(|o| player_key(o) != player_key(r)) {
                p_changes.push((*conn, Some(r.clone())));
            }
        }
        p_changes.extend(old_p.keys().filter(|c| !new_p.contains_key(c)).map(|c| (*c, None)));
        let mut s_changes: Vec<(SessionId, Option<SessionRow>)> = Vec::new();
        for (id, r) in new_s {
            if old_s.get(id).is_none_or(|o| session_key(o) != session_key(r)) {
                s_changes.push((*id, Some(r.clone())));
            }
        }
        s_changes.extend(old_s.keys().filter(|id| !new_s.contains_key(id)).map(|id| (*id, None)));
        for s in self.subs.values_mut() {
            if s.topics & topics::PLAYERS != 0 {
                for (c, r) in &p_changes {
                    s.pending.players.insert(*c, r.clone());
                }
            }
            if s.topics & topics::SESSIONS != 0 {
                for (id, r) in &s_changes {
                    s.pending.session(*id, r.clone());
                }
            }
        }
    }

    /// Whether a flush is due at `now` (µs); when it is, the next one is set [`FLUSH_US`] later.
    pub fn flush_due(&mut self, now: u64) -> bool {
        if now < self.next_flush {
            return false;
        }
        self.next_flush = now + FLUSH_US;
        true
    }

    /// Hands every session its waiting updates (and the health numbers to those that want them) without waiting.
    /// Returns the sessions whose writer has ended (closed by their connection's task soon after).
    pub fn flush(&mut self, health: Option<&Health>) -> Vec<u64> {
        let mut gone = Vec::new();
        for (sid, s) in &mut self.subs {
            if s.topics & topics::HEALTH != 0 {
                if let Some(h) = health {
                    s.pending.health = Some(h.clone());
                }
            }
            let lost = s.missed.saturating_add(std::mem::take(&mut s.pending.dropped));
            if lost == 0 && s.pending.is_empty() {
                continue;
            }
            let mut out = s.pending.take().into_iter();
            if lost > 0 {
                match s.tx.try_send(AdminEvent::Missed(lost)) {
                    Ok(()) => s.missed = 0,
                    Err(mpsc::error::TrySendError::Full(_)) => {
                        s.missed = lost.saturating_add(out.len() as u32);
                        continue;
                    }
                    Err(mpsc::error::TrySendError::Closed(_)) => {
                        gone.push(*sid);
                        continue;
                    }
                }
            }
            while let Some(e) = out.next() {
                match s.tx.try_send(e) {
                    Ok(()) => {}
                    Err(mpsc::error::TrySendError::Full(_)) => {
                        s.missed = s.missed.saturating_add(1 + out.len() as u32);
                        break;
                    }
                    Err(mpsc::error::TrySendError::Closed(_)) => {
                        gone.push(*sid);
                        break;
                    }
                }
            }
        }
        gone
    }
}

/// What an admin session's task tells the hub's loop. The loop answers (a `oneshot`) at once, or for an action once its
/// audit line is written (the writer thread), never waiting on the session; the session's task waits on the loop.
pub enum AdminEv {
    /// A session is open (after its `Hello`): the loop writes `session-open`, keeps its update queue and answers the
    /// `Welcome`.
    Open {
        sid: u64,
        caller: AdminCaller,
        events: mpsc::Sender<AdminEvent>,
        reply: tokio::sync::oneshot::Sender<AdminDown>,
    },
    /// One request of an open session (`Hello`, `Prove` and `Bye` are the session task's).
    Request { sid: u64, req: AdminUp, reply: tokio::sync::oneshot::Sender<AdminDown> },
    /// The session ended; `reads`: the read requests it made (the `session-close` line counts them).
    Close { sid: u64, reads: u32 },
    /// A remote operator said hello (the key way, [`super::remote`]): the loop answers the welcome's fields (as a
    /// watch session's; the remote session sends it with a challenge and no role). Nothing is written or kept.
    Info { reply: tokio::sync::oneshot::Sender<AdminDown> },
    /// A remote proof failed: the loop writes `auth-failed` naming the key it claimed (never the address).
    AuthFailed { key: [u8; 32], note: String },
}

/// Whether a request is an action (written to the audit log one by one) rather than a read.
pub fn is_action(req: &AdminUp) -> bool {
    use AdminUp::*;
    matches!(req, Kick { .. } | Mute { .. } | Unmute { .. } | Ban { .. } | Unban { .. } | Undo { .. } | CaseNote { .. })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caller() -> AdminCaller {
        AdminCaller { role: Role::Watch, actor: Actor::Local { uid: 1, user: "w".into() } }
    }

    fn player(conn: u64, name: &str, rtt: u16) -> PlayerRow {
        PlayerRow {
            conn,
            since_ms: 1,
            number: conn as u16,
            name: name.into(),
            key: None,
            fp: None,
            session: Some(SessionId::Hub),
            activity: ob_net_proto::Activity::default(),
            rtt_ms: rtt,
            kbps_in: 0,
            flags: 0,
            strikes: 0,
            muted_until: None,
        }
    }

    fn health(players: u32) -> Health {
        let mut h = test_health();
        h.players = players;
        h
    }

    fn test_health() -> Health {
        Health {
            uptime_s: 0,
            build: "ob-server test".into(),
            room_protocol: 6,
            players: 0,
            max_players: 64,
            connections: 0,
            rooms: 0,
            games: 0,
            world_instances: 0,
            world_players: 0,
            hub_players: 0,
            bytes_in_per_s: 0,
            bytes_out_per_s: 0,
            kicks_total: 0,
            refusals_last_min: 0,
            lockouts_now: 0,
            hub_tick_us_p50: 0,
            hub_tick_us_p99: 0,
            event_queue: 0,
            rss_mib: 0,
            store: None,
            rendezvous: Rendezvous::Off,
            relay_channels: None,
            report_sink: None,
            warnings: Vec::new(),
        }
    }

    fn drain(rx: &mut mpsc::Receiver<AdminEvent>) -> Vec<AdminEvent> {
        let mut v = Vec::new();
        while let Ok(e) = rx.try_recv() {
            v.push(e);
        }
        v
    }

    #[test]
    fn only_the_topics_asked_for_arrive() {
        let mut live = Live::default();
        let (tx, mut rx) = mpsc::channel(EVENT_QUEUE);
        live.open(1, caller(), tx);
        live.flush(Some(&health(1)));
        assert!(drain(&mut rx).is_empty(), "nothing before Subscribe");
        live.subscribe(1, topics::HEALTH);
        live.push(vec![AdminEvent::Report(ReportRow {
            seq: 1,
            time_ms: 1,
            key: [1; 32],
            fp: "0101-0101-0101-0101".into(),
            lines: Vec::new(),
        })]);
        live.flush(Some(&health(2)));
        assert_eq!(drain(&mut rx), vec![AdminEvent::Health(health(2))]);
    }

    #[test]
    fn changes_are_coalesced_to_the_newest_row() {
        let mut live = Live::default();
        let (tx, mut rx) = mpsc::channel(EVENT_QUEUE);
        live.open(1, caller(), tx);
        live.subscribe(1, topics::PLAYERS | topics::SESSIONS);
        // The first rows are only taken: the session reads the lists itself.
        live.rows(vec![player(1, "a", 10)], Vec::new());
        live.flush(None);
        assert!(drain(&mut rx).is_empty());
        // A ping change alone is no update; a renamed player is, twice in one window gives the newest row once.
        live.rows(vec![player(1, "a", 99)], Vec::new());
        live.rows(vec![player(1, "b", 99), player(2, "c", 5)], Vec::new());
        live.rows(vec![player(1, "d", 99), player(2, "c", 5)], Vec::new());
        live.rows(vec![player(1, "d", 99)], Vec::new());
        live.flush(None);
        assert_eq!(drain(&mut rx), vec![AdminEvent::Joined(player(1, "d", 99)), AdminEvent::Left { conn: 2 }]);
    }

    #[test]
    fn a_slow_reader_loses_updates_and_is_told_how_many() {
        let mut live = Live::default();
        let (tx, mut rx) = mpsc::channel(4);
        live.open(1, caller(), tx);
        live.subscribe(1, topics::HEALTH | topics::MODERATION);
        let line = |seq: u64| {
            AdminEvent::Action(AuditRow {
                seq,
                time_ms: 0,
                actor: Actor::Server,
                act: Act::Expire,
                target: None,
                scope: None,
                for_secs: None,
                reason: None,
                note: None,
                case: None,
                undo_of: None,
                undo_until_ms: None,
                affected: 0,
                undone_by: None,
            })
        };
        // Nobody reads: the queue (4) fills, the rest is counted, never waited for.
        live.push((1..=6).map(line).collect());
        let t = std::time::Instant::now();
        live.flush(Some(&health(1)));
        for _ in 0..1000 {
            live.push(vec![line(7)]);
            live.flush(Some(&health(1)));
        }
        assert!(t.elapsed() < std::time::Duration::from_secs(2), "the hub's loop never waits on a reader");
        let first = drain(&mut rx);
        assert_eq!(first, (1..=4).map(line).collect::<Vec<_>>());
        // With room again the session first hears how much it missed, then what is new.
        live.push(vec![line(8)]);
        live.flush(Some(&health(3)));
        let next = drain(&mut rx);
        // 2 lines and the health of the first flush, then 1000 × (a line and health).
        assert_eq!(next[0], AdminEvent::Missed(3 + 2000));
        assert_eq!(&next[1..], &[line(8), AdminEvent::Health(health(3))]);
        live.flush(None);
        assert!(drain(&mut rx).is_empty(), "Missed is told once");
    }

    #[test]
    fn a_reader_gone_is_reported() {
        let mut live = Live::default();
        let (tx, rx) = mpsc::channel(4);
        live.open(7, caller(), tx);
        live.subscribe(7, topics::HEALTH);
        drop(rx);
        assert_eq!(live.flush(Some(&health(1))), vec![7]);
    }

    #[test]
    fn too_many_lines_between_flushes_drop_the_oldest() {
        let mut live = Live::default();
        let (tx, mut rx) = mpsc::channel(EVENT_QUEUE);
        live.open(1, caller(), tx);
        live.subscribe(1, topics::REPORTS);
        let rep = |seq: u64| {
            AdminEvent::Report(ReportRow {
                seq,
                time_ms: 1,
                key: [1; 32],
                fp: "0101-0101-0101-0101".into(),
                lines: Vec::new(),
            })
        };
        live.push((1..=PENDING_LINES as u64 + 5).map(rep).collect());
        live.flush(None);
        let got = drain(&mut rx);
        assert_eq!(got[0], AdminEvent::Missed(5));
        assert_eq!(got[1], rep(6));
        assert_eq!(got.len(), PENDING_LINES + 1);
    }
}
