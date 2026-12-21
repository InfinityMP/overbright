//! The admin protocol's requests on the hub (#1079): every action and its undo, expiry, and the read queries, each
//! answered from the hub's own state in one step. The transport (the local socket, the remote key path) decodes and
//! validates a request, knows the session's role and actor, and hands it to [`Hub::admin_request`]; session messages
//! (`Hello`, `Prove`, `Bye`) and the live-update queue are the transport's.
//!
//! An action's order: the role, the target, the scope, the role's ceiling, the rate limits, then **the audit line**;
//! only when that is written does the state change (an `AuditFailing` refusal changes nothing), then the state file is
//! written. Expiry is checked when the hub takes the state ([`Hub::set_admin`], the start), when the operator's ban
//! file is read again, and on every tick.

use super::moderation::*;
use crate::hub::{ConnId, Hub, Stage};
use ob_net_proto::admin::*;
use ob_net_proto::{Activity, KickReason, RacePhase, Validate};

/// Who sent a request: its session's role and the audit log's actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminCaller {
    pub role: Role,
    pub actor: Actor,
}

/// The role a request needs; None: a session message the transport handles.
fn needs(req: &AdminUp) -> Option<Role> {
    use AdminUp::*;
    Some(match req {
        Hello { .. } | Prove { .. } | Bye => return None,
        Status { .. } | Sessions { .. } | Players { .. } | Player { .. } | Bans { .. } | Mutes { .. } => Role::Watch,
        Audit { .. } | Reports { .. } | Cases { .. } | Subscribe { .. } | Case { .. } => Role::Watch,
        Kick { .. } | Mute { .. } | Unmute { .. } | Ban { .. } | Unban { .. } | Undo { .. } | CaseNote { .. } => {
            Role::Moderate
        }
        Keys { .. } | AuditVerify { .. } => Role::Owner,
    })
}

fn id_of(req: &AdminUp) -> Option<u32> {
    use AdminUp::*;
    match req {
        Hello { .. } | Prove { .. } | Bye => None,
        Status { id } | Sessions { id, .. } | Players { id, .. } | Player { id, .. } | Bans { id, .. } => Some(*id),
        Mutes { id, .. } | Audit { id, .. } | Reports { id, .. } | Cases { id, .. } | Subscribe { id, .. } => Some(*id),
        Kick { id, .. } | Mute { id, .. } | Unmute { id, .. } | Ban { id, .. } | Unban { id, .. } => Some(*id),
        Undo { id, .. } | CaseNote { id, .. } | Keys { id } | AuditVerify { id } | Case { id, .. } => Some(*id),
    }
}

/// One page of a list: its total and the rows from `from`, at most `n`.
fn page<T>(v: Vec<T>, from: u32, n: u8) -> (u32, Vec<T>) {
    let total = u32::try_from(v.len()).unwrap_or(u32::MAX);
    (total, v.into_iter().skip(from as usize).take(usize::from(n)).collect())
}

/// A target as the hub sees it now.
struct Resolved {
    key: Option<[u8; 32]>,
    conns: Vec<ConnId>,
    name: Option<String>,
    /// The connection of a keyless target (its start, Unix ms).
    conn: Option<(ConnId, u64)>,
}

/// What an action line holds besides the actor and the reason.
struct Line {
    act: Act,
    target: AuditTarget,
    key: Option<[u8; 32]>,
    scope: Option<Scope>,
    for_secs: Option<u32>,
    undo_of: Option<u64>,
    affected: u16,
    /// The case the line belongs to when it is not the key's (a note).
    case: Option<u32>,
}

type Answer = Result<AdminDown, AdminRefusal>;

impl Hub {
    /// Takes the admin state (at the start): bans and mutes that ran out while the server was off expire now.
    pub fn set_admin(&mut self, admin: Admin, now: u64) {
        let clock = self.admin.clock;
        self.admin = admin;
        self.admin.clock = self.admin.clock.or(clock);
        self.admin_expire(now);
    }

    pub fn admin(&self) -> &Admin {
        &self.admin
    }

    /// The wall clock against the hub's (the server's tick; tests). Times in the admin protocol are Unix ms.
    pub fn admin_clock(&mut self, now: u64, unix_ms: u64) {
        self.admin.clock = Some((now, unix_ms));
    }

    /// The hub's time `now` as Unix ms.
    pub(crate) fn unix_ms(&self, now: u64) -> u64 {
        match self.admin.clock {
            Some((at, ms)) if now >= at => ms.saturating_add((now - at) / 1000),
            Some((at, ms)) => ms.saturating_sub((at - now) / 1000),
            None => {
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
            }
        }
    }

    /// Live updates since the last call (new audit lines of actions, kept reports), for the subscribed sessions.
    pub fn take_admin_events(&mut self) -> Vec<AdminEvent> {
        std::mem::take(&mut self.admin.events)
    }

    /// The welcome of a session on the local socket (#1079 L4): the peer's role, no challenge.
    pub fn admin_welcome(&self, role: Role) -> AdminDown {
        let w = |server_name: String| AdminDown::Welcome {
            version: ADMIN_VERSION,
            server_build: admin_text_clean(&format!("ob-server {}", env!("CARGO_PKG_VERSION")), limits::CLIENT_CHARS),
            room_protocol: ob_net_proto::PROTOCOL_VERSION,
            features: self.cfg.offered_features(),
            role: Some(role),
            challenge: None,
            undo_secs: self.admin.cfg.undo_secs,
            server_name,
        };
        // A name the server-info query would not tell is not told here either.
        let named = w(self.cfg.name.clone().unwrap_or_default());
        if named.validate().is_ok() { named } else { w(String::new()) }
    }

    /// Every player row and session row now, for the live updates (`Joined`/`Left`, `Session`/`SessionEnded`).
    pub fn admin_live_rows(&self, now: u64) -> (Vec<PlayerRow>, Vec<SessionRow>) {
        (self.admin_players(&PlayerFilter::default()), self.admin_sessions(now))
    }

    /// Writes a session's `session-open` or `session-close` line (the close line's note counts its reads). A log that
    /// cannot be written is logged; a session is never refused for it (reads change nothing).
    pub fn admin_session_line(&mut self, who: &AdminCaller, act: Act, note: Option<String>, now: u64) {
        let unix = self.unix_ms(now);
        let Some(audit) = self.admin.audit.as_mut() else { return };
        let row = AuditRow {
            seq: 0,
            time_ms: unix,
            actor: who.actor.clone(),
            act,
            target: None,
            scope: None,
            for_secs: None,
            reason: None,
            note,
            case: None,
            undo_of: None,
            undo_until_ms: None,
            affected: 0,
            undone_by: None,
        };
        match audit.append(row) {
            Ok(_) => self.admin.audit_failing = false,
            Err(e) => {
                if !self.admin.audit_failing {
                    log::warn!("admin: the audit log cannot be written ({e}); actions are refused until it can");
                }
                self.admin.audit_failing = true;
            }
        }
    }

    /// A line of the key way (#1079 L6) that names an operator key: `auth-failed` (by the key a failed proof claimed),
    /// `key-added` and `key-removed` (by the server, on a reload of the keys file). `note`: the keys file's note.
    pub fn admin_key_line(&mut self, actor: Actor, act: Act, key: &[u8; 32], note: Option<String>, now: u64) {
        let unix = self.unix_ms(now);
        let Some(audit) = self.admin.audit.as_mut() else { return };
        let row = AuditRow {
            seq: 0,
            time_ms: unix,
            actor,
            act,
            target: Some(AuditTarget { who: Target::Key(*key), fp: Some(fp(key)), name: None }),
            scope: None,
            for_secs: None,
            reason: None,
            note: note.filter(|n| !n.is_empty()),
            case: None,
            undo_of: None,
            undo_until_ms: None,
            affected: 0,
            undone_by: None,
        };
        match audit.append(row) {
            Ok(_) => self.admin.audit_failing = false,
            Err(e) => {
                if !self.admin.audit_failing {
                    log::warn!("admin: the audit log cannot be written ({e}); actions are refused until it can");
                }
                self.admin.audit_failing = true;
            }
        }
    }

    /// Answers one request of an open admin session: its answer, or `Refused` with its id.
    pub fn admin_request(&mut self, who: &AdminCaller, req: AdminUp, now: u64) -> AdminDown {
        let id = id_of(&req);
        let Some(need) = needs(&req) else {
            return AdminDown::Refused { id, why: AdminRefusal::OutOfOrder };
        };
        if who.role < need {
            return AdminDown::Refused { id, why: AdminRefusal::NotAllowed };
        }
        // The transport's decoder has validated it; a request made in-process is held to the same rules.
        if req.validate().is_err() {
            return AdminDown::Refused { id, why: AdminRefusal::NotAllowed };
        }
        match self.admin_answer(who, req, now) {
            Ok(a) => a,
            Err(why) => AdminDown::Refused { id, why },
        }
    }

    fn admin_answer(&mut self, who: &AdminCaller, req: AdminUp, now: u64) -> Answer {
        let unix = self.unix_ms(now);
        match req {
            AdminUp::Status { id } => Ok(AdminDown::Status { id, health: self.admin_health(now) }),
            AdminUp::Sessions { id, from, n } => {
                let (total, rows) = page(self.admin_sessions(now), from, n);
                Ok(AdminDown::Sessions { id, total, rows })
            }
            AdminUp::Players { id, from, n, filter } => {
                let (total, rows) = page(self.admin_players(&filter), from, n);
                Ok(AdminDown::Players { id, total, rows })
            }
            AdminUp::Player { id, target } => self.admin_player(id, &target),
            AdminUp::Bans { id, from, n, scope } => {
                let (total, rows) = page(self.admin_bans(scope), from, n);
                Ok(AdminDown::Bans { id, total, rows })
            }
            AdminUp::Mutes { id, from, n } => {
                let (total, rows) = page(self.admin_mutes(), from, n);
                Ok(AdminDown::Mutes { id, total, rows })
            }
            AdminUp::Audit { id, before_seq, n, target } => {
                let Some(a) = self.admin.audit.as_ref() else {
                    return Ok(AdminDown::Audit { id, rows: Vec::new(), head_seq: 0, checked: None });
                };
                let rows =
                    a.page(before_seq, usize::from(n), target.as_ref()).map_err(|_| AdminRefusal::AuditFailing)?;
                let (head_seq, checked) = (a.head().map_or(0, |h| h.seq), self.admin.last_check.clone());
                let rows = rows.into_iter().map(|r| self.admin.with_undone(r)).collect();
                Ok(AdminDown::Audit { id, rows, head_seq, checked })
            }
            AdminUp::Reports { id, from, n } => {
                if !self.cfg.reports.on() {
                    return Err(AdminRefusal::NoReports);
                }
                let (total, rows) = page(self.admin.reports.iter().rev().cloned().collect(), from, n);
                Ok(AdminDown::Reports { id, total, rows })
            }
            AdminUp::Cases { id, open_only, from, n } => {
                let mut cases: Vec<Case> =
                    self.admin.state.cases.iter().filter(|c| !open_only || c.open).cloned().collect();
                cases.sort_by(case_order);
                let (total, cases) = page(cases, from, n);
                let rows = cases.iter().map(|c| self.case_row(c)).collect();
                Ok(AdminDown::Cases { id, total, rows })
            }
            AdminUp::Case { id, case } => {
                let c =
                    self.admin.state.cases.iter().find(|c| c.case == case).cloned().ok_or(AdminRefusal::NoSuchCase)?;
                let reports = self
                    .admin
                    .reports
                    .iter()
                    .rev()
                    .filter(|r| r.key == c.key)
                    .take(limits::CASE_REPORTS)
                    .cloned()
                    .collect();
                let history = self.audit_of(&c.key, limits::CASE_HISTORY);
                Ok(AdminDown::Case { id, row: self.case_row(&c), reports, history })
            }
            AdminUp::Subscribe { id, topics } => Ok(AdminDown::Subscribed { id, topics }),
            // The operator keys are the remote path's (part L6); a server without them lists none.
            AdminUp::Keys { id } => Ok(AdminDown::Keys { id, rows: Vec::new() }),
            AdminUp::AuditVerify { id } => {
                // The journal's anchors are the command line's (`audit verify --from-journal`); here the log's own.
                let a = self.admin.audit.as_ref().ok_or(AdminRefusal::AuditFailing)?;
                let v = a.verify(&[], unix);
                if let Some(p) = &v.problem {
                    log::warn!("admin: the audit chain breaks: {p}");
                }
                self.admin.last_check = Some(v.check.clone());
                Ok(AdminDown::AuditChecked { id, check: v.check })
            }
            AdminUp::Kick { id, target, reason } => self.admin_kick(id, who, &target, reason, now),
            AdminUp::Mute { id, target, for_secs, reason } => self.admin_mute(id, who, &target, for_secs, reason, now),
            AdminUp::Unmute { id, target, reason } => self.admin_unmute(id, who, &target, reason, now),
            AdminUp::Ban { id, target, scope, for_secs, reason } => {
                self.admin_ban(id, who, &target, scope, for_secs, reason, now)
            }
            AdminUp::Unban { id, key, scope, reason } => self.admin_unban(id, who, key, scope, reason, now),
            AdminUp::Undo { id, action, reason } => self.admin_undo(id, who, action, reason, now),
            AdminUp::CaseNote { id, case, text, close } => self.admin_case_note(id, who, case, text, close, now),
            AdminUp::Hello { .. } | AdminUp::Prove { .. } | AdminUp::Bye => Err(AdminRefusal::OutOfOrder),
        }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Targets and lines.

    /// The name a connection plays under (a room or world player, or a member of the Server Lobby).
    fn conn_name(&self, cid: ConnId) -> Option<String> {
        if let Some(Stage::Joined(pid)) = self.conns.get(&cid).map(|c| c.stage) {
            return self.players.get(&pid).map(|p| p.profile.name.clone());
        }
        self.hubs.members.get(&cid).map(|m| m.profile.name.clone())
    }

    fn conns_of_key(&self, key: &[u8; 32]) -> Vec<ConnId> {
        let mut v: Vec<ConnId> = self.conns.iter().filter(|(_, c)| c.key == Some(*key)).map(|(&id, _)| id).collect();
        v.sort_unstable();
        v
    }

    fn resolve(&self, t: &Target) -> Result<Resolved, AdminRefusal> {
        match *t {
            Target::Key(k) => {
                let conns = self.conns_of_key(&k);
                let name = conns
                    .iter()
                    .find_map(|&c| self.conn_name(c))
                    .or_else(|| self.admin.case_of(&k).map(|c| c.last_name.clone()).filter(|n| !n.is_empty()));
                Ok(Resolved { key: Some(k), conns, name, conn: None })
            }
            Target::Conn { conn, since_ms } => {
                let c = self.conns.get(&conn).filter(|c| c.since_ms == since_ms).ok_or(AdminRefusal::TargetLeft)?;
                Ok(Resolved { key: c.key, conns: vec![conn], name: self.conn_name(conn), conn: Some((conn, since_ms)) })
            }
        }
    }

    fn audit_target(r: &Resolved, t: &Target) -> AuditTarget {
        let who = r.key.map_or(*t, Target::Key);
        AuditTarget { who, fp: r.key.as_ref().map(fp), name: r.name.clone() }
    }

    /// Writes an action's (or a note's) audit line after the rate limits: its seq, or the refusal. Nothing in the
    /// state has changed when this refuses.
    fn admin_line(
        &mut self,
        who: &AdminCaller,
        l: Line,
        reason: Option<Reason>,
        note: Option<String>,
        now: u64,
    ) -> Result<AuditRow, AdminRefusal> {
        let unix = self.unix_ms(now);
        let action = l.act.is_action();
        if action {
            self.admin
                .limit_check(&who.actor, now)
                .map_err(|(limit, secs)| AdminRefusal::RateLimited { limit, secs })?;
        }
        let case = l
            .case
            .or_else(|| l.key.map(|k| self.admin.case_of(&k).map_or(self.admin.state.next_case.max(1), |c| c.case)));
        let undo_window = action && l.act != Act::Undo;
        let mut row = AuditRow {
            seq: 0,
            time_ms: unix,
            actor: who.actor.clone(),
            act: l.act,
            target: Some(l.target.clone()),
            scope: l.scope,
            for_secs: l.for_secs,
            reason,
            note,
            case,
            undo_of: l.undo_of,
            undo_until_ms: undo_window.then(|| unix.saturating_add(u64::from(self.admin.cfg.undo_secs) * 1000)),
            affected: l.affected,
            undone_by: None,
        };
        let Some(audit) = self.admin.audit.as_mut() else {
            log::warn!("admin: {} refused: the server has no audit log", l.act.word());
            return Err(AdminRefusal::AuditFailing);
        };
        match audit.append(row.clone()) {
            Ok(written) => {
                row = written;
                self.admin.audit_failing = false;
            }
            Err(e) => {
                if !self.admin.audit_failing {
                    log::warn!("admin: the audit log cannot be written ({e}); actions are refused until it can");
                }
                self.admin.audit_failing = true;
                return Err(AdminRefusal::AuditFailing);
            }
        }
        if action {
            self.admin.limit_take(&who.actor, now);
        }
        if let Some(k) = l.key {
            let name = l.target.name.clone();
            self.admin.touch_case(&k, name.as_deref(), unix);
            if let Some(c) = self.admin.state.cases.iter_mut().find(|c| c.key == k) {
                if action {
                    c.actions = c.actions.saturating_add(1);
                    c.last_action = Some(row.seq);
                }
            }
        }
        log::info!(
            "admin: {} {} by {} (audit #{})",
            l.act.word(),
            l.target.fp.as_deref().unwrap_or("a connection without a key"),
            actor_words(&who.actor),
            row.seq
        );
        self.admin.events.push(AdminEvent::Action(row.clone()));
        Ok(row)
    }

    fn done(&mut self, id: u32, row: &AuditRow, prior: Option<Prior>) -> AdminDown {
        if row.act.is_action() && row.act != Act::Undo {
            self.admin.push_rec(ActionRec {
                seq: row.seq,
                act: row.act,
                time_ms: row.time_ms,
                undo_until_ms: row.undo_until_ms.unwrap_or(row.time_ms),
                target: row.target.clone().expect("an action has a target"),
                scope: row.scope,
                case: row.case,
                undone_by: None,
                prior,
            });
        }
        self.admin.save();
        AdminDown::Done { id, action: row.seq, undo_until_ms: row.undo_until_ms.unwrap_or(0), affected: row.affected }
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Actions.

    fn admin_kick(&mut self, id: u32, who: &AdminCaller, t: &Target, reason: Reason, now: u64) -> Answer {
        let r = self.resolve(t)?;
        if r.conns.is_empty() {
            return Err(AdminRefusal::NoSuchTarget);
        }
        let category = reason.category;
        let line = Line {
            act: Act::Kick,
            target: Self::audit_target(&r, t),
            key: r.key,
            scope: None,
            for_secs: Some(limits::KICK_BAR_SECS),
            undo_of: None,
            affected: r.conns.len().min(usize::from(u16::MAX)) as u16,
            case: None,
        };
        let row = self.admin_line(who, line, Some(reason), None, now)?;
        if let Some(k) = r.key {
            self.moderation.barred.insert(fp(&k), now.saturating_add(self.cfg.kick_bar_us));
        }
        for c in r.conns {
            self.kick(c, KickReason::Other(kick_text(category)), now);
        }
        Ok(self.done(id, &row, None))
    }

    fn admin_mute(
        &mut self,
        id: u32,
        who: &AdminCaller,
        t: &Target,
        for_secs: u32,
        reason: Reason,
        now: u64,
    ) -> Answer {
        let r = self.resolve(t)?;
        let unix = self.unix_ms(now);
        let line = Line {
            act: Act::Mute,
            target: Self::audit_target(&r, t),
            key: r.key,
            scope: None,
            for_secs: Some(for_secs),
            undo_of: None,
            affected: 0,
            case: None,
        };
        let row = self.admin_line(who, line, Some(reason.clone()), None, now)?;
        let until_ms = unix.saturating_add(u64::from(for_secs) * 1000);
        let prior = match (r.key, r.conn) {
            (Some(key), _) => {
                let old =
                    self.admin.state.mutes.iter().position(|m| m.key == key).map(|i| self.admin.state.mutes.remove(i));
                let m = AdminMute {
                    key,
                    until_ms,
                    action: row.seq,
                    by: who.actor.clone(),
                    reason,
                    since_ms: unix,
                    name: r.name,
                };
                self.admin.state.mutes.push(m);
                old.map(Prior::Mute)
            }
            (None, Some((conn, since_conn_ms))) => {
                let m = ConnMute {
                    since_conn_ms,
                    until_ms,
                    action: row.seq,
                    by: who.actor.clone(),
                    reason,
                    since_ms: unix,
                    name: r.name,
                };
                self.admin.conn_mutes.insert(conn, m);
                None
            }
            (None, None) => None,
        };
        Ok(self.done(id, &row, prior))
    }

    /// The operator's own chat ban of a key, if one holds: the file and line (or the command line).
    fn chat_ban_in_file(&self, key: &[u8; 32]) -> Option<AdminRefusal> {
        let f = fp(key);
        if let Some((_, line)) = self.cfg.chat_ban_lines.iter().find(|(b, _)| b.eq_ignore_ascii_case(&f)) {
            return Some(AdminRefusal::InFile { file: FileKind::ChatBanFile, line: *line });
        }
        self.cfg
            .chat_bans
            .iter()
            .any(|b| b.eq_ignore_ascii_case(&f))
            .then_some(AdminRefusal::InFile { file: FileKind::CommandLine, line: 0 })
    }

    /// The operator's own server ban of a key, if one holds.
    fn server_ban_in_file(&self, key: &[u8; 32]) -> Option<AdminRefusal> {
        let f = fp(key);
        if let Some((_, line)) = self.moderation.file_bans.iter().find(|(b, _)| *b == f) {
            return Some(AdminRefusal::InFile { file: FileKind::BanFile, line: *line });
        }
        self.cfg
            .bans
            .iter()
            .any(|b| b.eq_ignore_ascii_case(&f))
            .then_some(AdminRefusal::InFile { file: FileKind::CommandLine, line: 0 })
    }

    fn admin_unmute(&mut self, id: u32, who: &AdminCaller, t: &Target, reason: Reason, now: u64) -> Answer {
        let r = self.resolve(t)?;
        let line = |act| Line {
            act,
            target: Self::audit_target(&r, t),
            key: r.key,
            scope: None,
            for_secs: None,
            undo_of: None,
            affected: 0,
            case: None,
        };
        match (r.key, r.conn) {
            (Some(key), _) => {
                // A key in the operator's chat ban list stays refused whatever the admin lifts: say where it is.
                if let Some(in_file) = self.chat_ban_in_file(&key) {
                    return Err(in_file);
                }
                let i = self.admin.state.mutes.iter().position(|m| m.key == key).ok_or(AdminRefusal::NoSuchTarget)?;
                let row = self.admin_line(who, line(Act::Unmute), Some(reason), None, now)?;
                let old = self.admin.state.mutes.remove(i);
                Ok(self.done(id, &row, Some(Prior::Mute(old))))
            }
            (None, Some((conn, _))) => {
                if !self.admin.conn_mutes.contains_key(&conn) {
                    return Err(AdminRefusal::NoSuchTarget);
                }
                let row = self.admin_line(who, line(Act::Unmute), Some(reason), None, now)?;
                self.admin.conn_mutes.remove(&conn);
                Ok(self.done(id, &row, None))
            }
            (None, None) => Err(AdminRefusal::NoSuchTarget),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn admin_ban(
        &mut self,
        id: u32,
        who: &AdminCaller,
        t: &Target,
        scope: Scope,
        for_secs: Option<u32>,
        reason: Reason,
        now: u64,
    ) -> Answer {
        let r = self.resolve(t)?;
        let key = r.key.ok_or(AdminRefusal::NeedsKey)?;
        if scope == Scope::Rankings && self.admin.rankings.is_none() {
            return Err(AdminRefusal::NoStore);
        }
        match for_secs {
            None if who.role != Role::Owner => return Err(AdminRefusal::TooLong { max_secs: 0 }),
            Some(s) if s > who.role.max_ban_secs() => {
                return Err(AdminRefusal::TooLong { max_secs: who.role.max_ban_secs() });
            }
            _ => {}
        }
        let removed = if scope == Scope::Server { self.conns_of_key(&key) } else { Vec::new() };
        let line = Line {
            act: Act::Ban,
            target: Self::audit_target(&r, t),
            key: Some(key),
            scope: Some(scope),
            for_secs,
            undo_of: None,
            affected: removed.len().min(usize::from(u16::MAX)) as u16,
            case: None,
        };
        let row = self.admin_line(who, line, Some(reason.clone()), None, now)?;
        let unix = row.time_ms;
        let old = self
            .admin
            .state
            .bans
            .iter()
            .position(|b| b.key == key && b.scope == scope)
            .map(|i| self.admin.state.bans.remove(i));
        let until_ms = for_secs.map(|s| unix.saturating_add(u64::from(s) * 1000));
        let ban = AdminBan { key, scope, until_ms, action: row.seq, by: who.actor.clone(), reason, since_ms: unix };
        self.admin_ban_on(ban, now);
        Ok(self.done(id, &row, old.map(Prior::Ban)))
    }

    /// A ban in force: kept, the store told (`Rankings`), proven connections of the key removed (`Server`).
    fn admin_ban_on(&mut self, ban: AdminBan, now: u64) {
        let (key, scope) = (ban.key, ban.scope);
        if scope == Scope::Rankings {
            let note = format!("{}: {}", ban.reason.category.word(), ban.reason.text);
            if let Some(s) = self.admin.rankings.as_mut() {
                if let Err(e) = s.ban(&key, &note, (ban.since_ms / 1000) as i64) {
                    log::warn!("admin: the store's ban table did not take {} ({e})", fp(&key));
                }
            }
        }
        self.admin.state.bans.push(ban);
        if scope == Scope::Server {
            for c in self.conns_of_key(&key) {
                self.kick(c, KickReason::Banned, now);
            }
        }
    }

    fn admin_ban_off(&mut self, i: usize) -> AdminBan {
        let b = self.admin.state.bans.remove(i);
        if b.scope == Scope::Rankings {
            if let Some(s) = self.admin.rankings.as_mut() {
                if let Err(e) = s.unban(&b.key) {
                    log::warn!("admin: the store's ban table did not lift {} ({e})", fp(&b.key));
                }
            }
        }
        b
    }

    fn admin_unban(
        &mut self,
        id: u32,
        who: &AdminCaller,
        key: [u8; 32],
        scope: Scope,
        reason: Reason,
        now: u64,
    ) -> Answer {
        let in_file = match scope {
            Scope::Server => self.server_ban_in_file(&key),
            Scope::Chat => self.chat_ban_in_file(&key),
            Scope::Rankings => None,
        };
        if let Some(f) = in_file {
            return Err(f);
        }
        if scope == Scope::Rankings && self.admin.rankings.is_none() {
            return Err(AdminRefusal::NoStore);
        }
        let i = self
            .admin
            .state
            .bans
            .iter()
            .position(|b| b.key == key && b.scope == scope)
            .ok_or(AdminRefusal::NoSuchTarget)?;
        let t = Target::Key(key);
        let r = self.resolve(&t)?;
        let line = Line {
            act: Act::Unban,
            target: Self::audit_target(&r, &t),
            key: Some(key),
            scope: Some(scope),
            for_secs: None,
            undo_of: None,
            affected: 0,
            case: None,
        };
        let row = self.admin_line(who, line, Some(reason), None, now)?;
        let old = self.admin_ban_off(i);
        Ok(self.done(id, &row, Some(Prior::Ban(old))))
    }

    fn admin_undo(&mut self, id: u32, who: &AdminCaller, action: u64, reason: Reason, now: u64) -> Answer {
        let unix = self.unix_ms(now);
        let Some(rec) = self.admin.rec(action).cloned() else {
            let known = self.admin.audit.as_ref().and_then(|a| a.find(action).ok().flatten());
            return Err(match known {
                // An action too old for the bookkeeping: nothing of it is left to reverse.
                Some(r) if r.act.is_action() && r.act != Act::Undo => AdminRefusal::NoSuchTarget,
                _ => AdminRefusal::NoSuchAction,
            });
        };
        if rec.undone_by.is_some() {
            return Err(AdminRefusal::AlreadyUndone);
        }
        if unix > rec.undo_until_ms && who.role != Role::Owner {
            return Err(AdminRefusal::UndoExpired);
        }
        let key = match rec.target.who {
            Target::Key(k) => Some(k),
            Target::Conn { .. } => None,
        };
        // What the undo does, checked before anything is written.
        enum Step {
            LiftBar([u8; 32]),
            Nothing,
            DropBan(usize, Option<AdminBan>),
            DropMute(usize, Option<AdminMute>),
            DropConnMute(ConnId),
            PutBan(AdminBan),
            PutMute(AdminMute),
        }
        let alive_ban = |b: &AdminBan| b.until_ms.is_none_or(|u| u > unix);
        let step = match rec.act {
            Act::Kick => key.map_or(Step::Nothing, Step::LiftBar),
            Act::Ban => {
                let i =
                    self.admin.state.bans.iter().position(|b| b.action == action).ok_or(AdminRefusal::NoSuchTarget)?;
                let prior = match &rec.prior {
                    Some(Prior::Ban(b)) if alive_ban(b) => Some(b.clone()),
                    _ => None,
                };
                Step::DropBan(i, prior)
            }
            Act::Mute => match key {
                Some(_) => {
                    let i = self
                        .admin
                        .state
                        .mutes
                        .iter()
                        .position(|m| m.action == action)
                        .ok_or(AdminRefusal::NoSuchTarget)?;
                    let prior = match &rec.prior {
                        Some(Prior::Mute(m)) if m.until_ms > unix => Some(m.clone()),
                        _ => None,
                    };
                    Step::DropMute(i, prior)
                }
                None => {
                    let c = self.admin.conn_mutes.iter().find(|(_, m)| m.action == action).map(|(&c, _)| c);
                    Step::DropConnMute(c.ok_or(AdminRefusal::NoSuchTarget)?)
                }
            },
            Act::Unban => match &rec.prior {
                Some(Prior::Ban(b))
                    if alive_ban(b) && !self.admin.state.bans.iter().any(|x| x.key == b.key && x.scope == b.scope) =>
                {
                    Step::PutBan(b.clone())
                }
                _ => return Err(AdminRefusal::NoSuchTarget),
            },
            Act::Unmute => match &rec.prior {
                Some(Prior::Mute(m)) if m.until_ms > unix && !self.admin.state.mutes.iter().any(|x| x.key == m.key) => {
                    Step::PutMute(m.clone())
                }
                _ => return Err(AdminRefusal::NoSuchTarget),
            },
            _ => return Err(AdminRefusal::NoSuchAction),
        };
        let affected = match &step {
            Step::PutBan(b) if b.scope == Scope::Server => {
                self.conns_of_key(&b.key).len().min(usize::from(u16::MAX)) as u16
            }
            _ => 0,
        };
        let line = Line {
            act: Act::Undo,
            target: rec.target.clone(),
            key,
            scope: rec.scope,
            for_secs: None,
            undo_of: Some(action),
            affected,
            case: None,
        };
        let row = self.admin_line(who, line, Some(reason), None, now)?;
        match step {
            Step::LiftBar(k) => {
                self.moderation.barred.remove(&fp(&k));
            }
            Step::Nothing => {}
            Step::DropBan(i, prior) => {
                self.admin_ban_off(i);
                if let Some(b) = prior {
                    self.admin_ban_on(b, now);
                }
            }
            Step::DropMute(i, prior) => {
                self.admin.state.mutes.remove(i);
                if let Some(m) = prior {
                    self.admin.state.mutes.push(m);
                }
            }
            Step::DropConnMute(c) => {
                self.admin.conn_mutes.remove(&c);
            }
            Step::PutBan(b) => self.admin_ban_on(b, now),
            Step::PutMute(m) => self.admin.state.mutes.push(m),
        }
        if let Some(r) = self.admin.state.actions.iter_mut().find(|r| r.seq == action) {
            r.undone_by = Some(row.seq);
        }
        Ok(self.done(id, &row, None))
    }

    fn admin_case_note(
        &mut self,
        id: u32,
        who: &AdminCaller,
        case: u32,
        text: String,
        close: bool,
        now: u64,
    ) -> Answer {
        let c = self.admin.state.cases.iter().find(|c| c.case == case).cloned().ok_or(AdminRefusal::NoSuchCase)?;
        let name = Some(c.last_name.clone()).filter(|n| !n.is_empty());
        let line = Line {
            act: if close { Act::CaseClose } else { Act::CaseNote },
            target: AuditTarget { who: Target::Key(c.key), fp: Some(fp(&c.key)), name },
            key: None,
            scope: None,
            for_secs: None,
            undo_of: None,
            affected: 0,
            case: Some(case),
        };
        let row = self.admin_line(who, line, None, Some(text), now)?;
        if let Some(x) = self.admin.state.cases.iter_mut().find(|x| x.case == case) {
            x.updated_ms = row.time_ms;
            if close {
                x.open = false;
            }
        }
        Ok(self.done(id, &row, None))
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Expiry, the chat and ban checks, reports.

    /// Ends timed admin bans and mutes whose time is up (an `expire` line each), and mutes of connections that left.
    pub(crate) fn admin_expire(&mut self, now: u64) {
        let unix = self.unix_ms(now);
        if let Some(a) = self.admin.audit.as_mut() {
            a.tick(unix);
        }
        let gone: Vec<ConnId> = self
            .admin
            .conn_mutes
            .iter()
            .filter(|(c, m)| m.until_ms <= unix || self.conns.get(c).is_none_or(|x| x.since_ms != m.since_conn_ms))
            .map(|(&c, _)| c)
            .collect();
        for c in gone {
            self.admin.conn_mutes.remove(&c);
        }
        let mut changed = false;
        while let Some(i) = self.admin.state.bans.iter().position(|b| b.until_ms.is_some_and(|u| u <= unix)) {
            let b = self.admin_ban_off(i);
            self.expire_line(&b.key, Some(b.scope), b.action, now);
            changed = true;
        }
        while let Some(i) = self.admin.state.mutes.iter().position(|m| m.until_ms <= unix) {
            let m = self.admin.state.mutes.remove(i);
            self.expire_line(&m.key, None, m.action, now);
            changed = true;
        }
        if changed {
            self.admin.save();
        }
    }

    /// The audit line of an ended ban or mute. Expiry is the server's own: it happens whether or not the line is
    /// written (a failure is logged).
    fn expire_line(&mut self, key: &[u8; 32], scope: Option<Scope>, of: u64, now: u64) {
        let unix = self.unix_ms(now);
        let t = Target::Key(*key);
        let name = self.resolve(&t).ok().and_then(|r| r.name);
        let row = AuditRow {
            seq: 0,
            time_ms: unix,
            actor: Actor::Server,
            act: Act::Expire,
            target: Some(AuditTarget { who: t, fp: Some(fp(key)), name }),
            scope,
            for_secs: None,
            reason: None,
            note: None,
            case: self.admin.case_of(key).map(|c| c.case),
            // Not an undo: `undo_of` would mark the action undone. The log line names the ended action in the journal.
            undo_of: None,
            undo_until_ms: None,
            affected: 0,
            undone_by: None,
        };
        log::info!(
            "admin: the {} of {} (audit #{of}) has run out",
            if scope.is_some() { "ban" } else { "mute" },
            fp(key)
        );
        match self.admin.audit.as_mut().map(|a| a.append(row)) {
            Some(Ok(written)) => self.admin.events.push(AdminEvent::Action(written)),
            Some(Err(e)) => log::warn!("admin: the expiry of {} is not in the audit log ({e})", fp(key)),
            None => {}
        }
    }

    pub(crate) fn admin_server_banned(&self, key: &[u8; 32], now: u64) -> bool {
        let unix = self.unix_ms(now);
        self.admin.ban_of(key, Scope::Server, unix).is_some()
    }

    pub(crate) fn admin_chat_banned(&self, key: &[u8; 32]) -> bool {
        // Ended bans go at the next tick (50 ms); a check here needs no clock.
        self.admin.state.bans.iter().any(|b| b.key == *key && b.scope == Scope::Chat)
    }

    /// An operator's mute holds on this connection (by its key, or on the connection itself).
    pub(crate) fn admin_muted_conn(&self, cid: ConnId) -> bool {
        let Some(c) = self.conns.get(&cid) else { return false };
        if c.key.is_some_and(|k| self.admin.state.mutes.iter().any(|m| m.key == k)) {
            return true;
        }
        self.admin.conn_mutes.get(&cid).is_some_and(|m| m.since_conn_ms == c.since_ms)
    }

    pub(crate) fn admin_muted(&self, pid: u32) -> bool {
        self.players.get(&pid).is_some_and(|p| self.admin_muted_conn(p.conn))
    }

    /// A chat report the hub queued (#761): kept for the queries, and its key's case opened or reopened.
    pub(crate) fn admin_report(&mut self, key: [u8; 32], lines: &[crate::report::ReportedLine], now: u64) {
        let unix = self.unix_ms(now);
        let lines = lines
            .iter()
            .rev()
            .take(limits::REPORT_LINES)
            .rev()
            .map(|l| ReportLine { secs_before: l.secs_before.min(u64::from(u32::MAX)) as u32, text: l.text.clone() })
            .collect();
        let name = self.resolve(&Target::Key(key)).ok().and_then(|r| r.name);
        self.admin.touch_case(&key, name.as_deref(), unix);
        let row = self.admin.keep_report(key, lines, unix);
        self.admin.events.push(AdminEvent::Report(row));
        self.admin.save();
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Queries.

    fn session_of_room(&self, room: &str) -> Option<SessionId> {
        let r = self.rooms.get(room)?;
        if let Some(w) = r.world {
            return Some(SessionId::World(w));
        }
        if let Some(g) = self.games.game_of_room(room) {
            return Some(SessionId::Game(g));
        }
        Some(SessionId::Room(room_number(room)))
    }

    fn session_of_conn(&self, cid: ConnId) -> Option<SessionId> {
        if let Some(Stage::Joined(pid)) = self.conns.get(&cid).map(|c| c.stage) {
            return self.players.get(&pid).and_then(|p| self.session_of_room(&p.room));
        }
        self.hubs.members.contains_key(&cid).then_some(SessionId::Hub)
    }

    fn player_row(&self, cid: ConnId) -> Option<PlayerRow> {
        let c = self.conns.get(&cid)?;
        let (number, name, activity, flags) = match c.stage {
            Stage::Joined(pid) => {
                let p = self.players.get(&pid)?;
                (pid, p.profile.name.clone(), p.activity, p.flags)
            }
            _ => {
                let m = self.hubs.members.get(&cid)?;
                (m.id, m.profile.name.clone(), Activity::default(), 0)
            }
        };
        let secs = self.traffic_now.saturating_sub(c.connected_us).max(1_000_000) / 1_000_000;
        let muted_until = match c.key {
            Some(k) if self.chat_ban_in_file(&k).is_some() || self.admin_chat_banned(&k) => Some(FOREVER),
            Some(k) => self.admin.state.mutes.iter().find(|m| m.key == k).map(|m| m.until_ms),
            None => None,
        }
        .or_else(|| self.admin.conn_mutes.get(&cid).filter(|m| m.since_conn_ms == c.since_ms).map(|m| m.until_ms));
        Some(PlayerRow {
            conn: cid,
            since_ms: c.since_ms,
            number: u16::try_from(number).unwrap_or(u16::MAX),
            name,
            key: c.key,
            fp: c.key.as_ref().map(fp),
            session: self.session_of_conn(cid),
            activity,
            rtt_ms: (c.link_us / 8 / 1000).min(u64::from(u16::MAX)) as u16,
            kbps_in: (c.traffic.bytes_in * 8 / 1000 / secs).min(u64::from(u32::MAX)) as u32,
            flags: flags.min(u32::from(u16::MAX)) as u16,
            strikes: c.strikes.min(u32::from(u16::MAX)) as u16,
            muted_until,
        })
    }

    fn admin_players(&self, f: &PlayerFilter) -> Vec<PlayerRow> {
        let mut ids: Vec<ConnId> = self.conns.keys().copied().collect();
        ids.sort_unstable();
        let text = f.text.as_ref().map(|t| t.to_lowercase());
        ids.into_iter()
            .filter_map(|c| self.player_row(c))
            .filter(|r| f.session.is_none_or(|s| r.session == Some(s)))
            .filter(|r| !f.keyed_only || r.key.is_some())
            .filter(|r| {
                text.as_ref()
                    .is_none_or(|t| r.name.to_lowercase().contains(t) || r.fp.as_ref().is_some_and(|x| x.contains(t)))
            })
            .collect()
    }

    fn admin_player(&self, id: u32, t: &Target) -> Answer {
        let r = self.resolve(t)?;
        let cid = *r.conns.first().ok_or(AdminRefusal::NoSuchTarget)?;
        let row = self.player_row(cid).ok_or(AdminRefusal::NoSuchTarget)?;
        let car = match self.conns.get(&cid).map(|c| c.stage) {
            Some(Stage::Joined(pid)) => self.players.get(&pid).map_or(0, |p| p.profile.car),
            _ => self.hubs.members.get(&cid).map_or(0, |m| m.profile.car),
        };
        let (reports, actions, case) = match r.key {
            Some(k) => (
                self.admin.reports.iter().filter(|x| x.key == k).count().min(usize::from(u16::MAX)) as u16,
                self.audit_of(&k, limits::DETAIL_ACTIONS),
                self.admin.case_of(&k).map(|c| c.case),
            ),
            None => (0, Vec::new(), None),
        };
        Ok(AdminDown::Player { id, detail: PlayerDetail { row, car, reports, actions, case } })
    }

    fn audit_of(&self, key: &[u8; 32], n: usize) -> Vec<AuditRow> {
        let rows = self.admin.audit.as_ref().and_then(|a| a.page(None, n, Some(key)).ok()).unwrap_or_default();
        rows.into_iter().map(|r| self.admin.with_undone(r)).collect()
    }

    fn case_row(&self, c: &Case) -> CaseRow {
        let last_action = c
            .last_action
            .and_then(|s| self.admin.audit.as_ref().and_then(|a| a.find(s).ok().flatten()))
            .map(|r| self.admin.with_undone(r));
        CaseRow {
            case: c.case,
            key: c.key,
            fp: fp(&c.key),
            last_name: c.last_name.clone(),
            opened_ms: c.opened_ms,
            updated_ms: c.updated_ms,
            state: if c.open { CaseState::Open } else { CaseState::Closed },
            reports: c.reports,
            actions: c.actions,
            last_action,
        }
    }

    fn admin_bans(&self, scope: Option<Scope>) -> Vec<BanRow> {
        let mut admin: Vec<&AdminBan> = self.admin.state.bans.iter().collect();
        admin.sort_by(|a, b| b.since_ms.cmp(&a.since_ms).then(b.action.cmp(&a.action)));
        let mut v: Vec<BanRow> = admin
            .into_iter()
            .map(|b| BanRow {
                key: Some(b.key),
                fp: fp(&b.key),
                scope: b.scope,
                until_ms: b.until_ms,
                source: Source::Admin {
                    action: b.action,
                    by: b.by.clone(),
                    reason: b.reason.clone(),
                    since_ms: b.since_ms,
                },
            })
            .collect();
        let file = |fp: &str, scope, file, line| BanRow {
            key: None,
            fp: fp.to_string(),
            scope,
            until_ms: None,
            source: Source::File { file, line },
        };
        for (f, line) in &self.moderation.file_bans {
            v.push(file(f, Scope::Server, FileKind::BanFile, *line));
        }
        for f in &self.cfg.bans {
            v.push(file(&f.to_ascii_lowercase(), Scope::Server, FileKind::CommandLine, 0));
        }
        for (f, line) in &self.cfg.chat_ban_lines {
            v.push(file(&f.to_ascii_lowercase(), Scope::Chat, FileKind::ChatBanFile, *line));
        }
        for f in &self.cfg.chat_bans {
            if !self.cfg.chat_ban_lines.iter().any(|(b, _)| b.eq_ignore_ascii_case(f)) {
                v.push(file(&f.to_ascii_lowercase(), Scope::Chat, FileKind::CommandLine, 0));
            }
        }
        v.retain(|b| scope.is_none_or(|s| b.scope == s) && fingerprint_ok(&b.fp));
        v
    }

    fn admin_mutes(&self) -> Vec<MuteRow> {
        let mut keyed: Vec<&AdminMute> = self.admin.state.mutes.iter().collect();
        keyed.sort_by(|a, b| b.since_ms.cmp(&a.since_ms).then(b.action.cmp(&a.action)));
        let mut v: Vec<MuteRow> = keyed
            .into_iter()
            .map(|m| MuteRow {
                target: Some(Target::Key(m.key)),
                fp: Some(fp(&m.key)),
                name: m.name.clone(),
                until_ms: m.until_ms,
                source: Source::Admin {
                    action: m.action,
                    by: m.by.clone(),
                    reason: m.reason.clone(),
                    since_ms: m.since_ms,
                },
            })
            .collect();
        let mut conns: Vec<(&ConnId, &ConnMute)> = self.admin.conn_mutes.iter().collect();
        conns.sort_by_key(|(c, _)| **c);
        for (&conn, m) in conns {
            v.push(MuteRow {
                target: Some(Target::Conn { conn, since_ms: m.since_conn_ms }),
                fp: None,
                name: m.name.clone(),
                until_ms: m.until_ms,
                source: Source::Admin {
                    action: m.action,
                    by: m.by.clone(),
                    reason: m.reason.clone(),
                    since_ms: m.since_ms,
                },
            });
        }
        v
    }

    fn admin_sessions(&self, now: u64) -> Vec<SessionRow> {
        let mut v = Vec::new();
        for (key, r) in &self.rooms {
            let Some(id) = self.session_of_room(key) else { continue };
            let racing = r.race.as_ref().map(|x| x.phase());
            let state = match racing {
                _ if r.world.is_some() => SessionState::Roaming,
                Some(RacePhase::Loading { .. } | RacePhase::Countdown { .. }) => SessionState::Countdown,
                Some(RacePhase::Running { .. }) => SessionState::Racing,
                Some(_) => SessionState::Results,
                None if r.players.iter().any(|p| self.players.get(p).is_some_and(|p| p.results)) => {
                    SessionState::Results
                }
                None if r.lobby.as_ref().is_some_and(|l| l.countdown.is_some()) => SessionState::Countdown,
                None => SessionState::Lobby,
            };
            let setup = r.race.as_ref().map(|x| x.setup()).or_else(|| r.lobby.as_ref().map(|l| l.setup.race));
            let capacity = if r.world.is_some() { usize::from(self.world_capacity()) } else { self.capacity(r) };
            let name = match id {
                SessionId::Game(_) => r.lobby.as_ref().map(|l| l.setup.name.clone()).unwrap_or_default(),
                _ => String::new(),
            };
            v.push(SessionRow {
                id,
                name,
                players: r.players.len().min(usize::from(u16::MAX)) as u16,
                capacity: capacity.min(usize::from(u16::MAX)) as u16,
                state,
                mode: setup.map(|s| s.mode as u8),
                track: setup.map(|s| s.track),
                age_s: (now.saturating_sub(r.opened_us) / 1_000_000).min(u64::from(u32::MAX)) as u32,
            });
        }
        if !self.hubs.members.is_empty() {
            v.push(SessionRow {
                id: SessionId::Hub,
                name: String::new(),
                players: self.hubs.members.len().min(usize::from(u16::MAX)) as u16,
                capacity: 0,
                state: SessionState::Lobby,
                mode: None,
                track: None,
                age_s: 0,
            });
        }
        v
    }

    /// The health numbers the hub knows (players, sessions, kicks are the hub's; traffic rates, the tick's timing,
    /// memory, the store and the rendezvous are the server's, which fills them in).
    pub fn admin_health(&self, _now: u64) -> Health {
        let world: Vec<&crate::hub::Room> = self.rooms.values().filter(|r| r.world.is_some()).collect();
        let games = self.rooms.keys().filter(|k| self.games.game_of_room(k).is_some()).count();
        let mut warnings = Vec::new();
        if self.admin.audit_failing || self.admin.audit.as_ref().is_some_and(|a| a.failing()) {
            warnings.push(HealthWarning::AuditWriteFailing);
        }
        if self.admin.state_failing {
            warnings.push(HealthWarning::StateWriteFailing);
        }
        let n = |x: usize| x.min(u32::MAX as usize) as u32;
        Health {
            uptime_s: 0,
            build: format!("ob-server {}", env!("CARGO_PKG_VERSION")),
            room_protocol: ob_net_proto::PROTOCOL_VERSION,
            players: n(self.players.len() + self.hubs.members.len()),
            max_players: n(self.cfg.max_players),
            connections: n(self.conns.len()),
            rooms: n(self.rooms.len() - world.len()),
            games: n(games),
            world_instances: n(world.len()),
            world_players: n(world.iter().map(|r| r.players.len()).sum()),
            hub_players: n(self.hubs.members.len()),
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
            warnings,
        }
    }
}

/// A plain room's number in the admin lists: a hash of its name (a room's name is its join code's room part, which
/// the admin view does not show).
fn room_number(room: &str) -> u32 {
    room.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193))
}

fn actor_words(a: &Actor) -> String {
    match a {
        Actor::Local { uid, user } => format!("{user} (uid {uid})"),
        Actor::Key { key, .. } => format!("operator key {}", fp(key)),
        Actor::Server => "the server".into(),
    }
}
