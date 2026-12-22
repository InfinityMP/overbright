//! The admin's moderation state (#1079): bans, mutes, cases and the undo bookkeeping the admin protocol's actions
//! make, kept in a state file the server writes itself (`admin-state`, default `moderation.json` beside the identity
//! file). The operator's own files (`ban-file`, `chat-ban-file`, the command line) are never written: their entries
//! are read, shown with [`Source::File`], and lifted only there.
//!
//! - **The state file** is machine-written JSON, replaced atomically (a temporary file beside it, fsync, rename) with
//!   mode 0600. A file that does not read stops the start with its path and the reason ([`Admin::open`]); a missing
//!   file is an empty state.
//! - **The audit log** is written through [`super::audit::Audit`] (the chained JSONL writer). Every action writes
//!   its line first; when that fails the action is refused `AuditFailing` and nothing changes.
//! - **Rate limits**: per operator a burst of [`limits::ACTION_BURST`], then `admin-actions-per-minute`; per server
//!   `admin-actions-per-hour` in any hour. A refused action says which limit and when it frees up; it is never queued.

use ob_net_proto::admin::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// The admin settings (`admin-state`, `admin-undo-minutes`, `admin-actions-per-minute`, `admin-actions-per-hour`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdminConfig {
    /// The state file; `None`: kept in memory only (a game that hosts, tests).
    pub state: Option<PathBuf>,
    /// The undo window, seconds ([`DEFAULT_UNDO_SECS`]).
    pub undo_secs: u32,
    /// An operator's actions a minute after its burst of [`limits::ACTION_BURST`].
    pub actions_per_minute: u32,
    /// Actions on the whole server in any hour.
    pub actions_per_hour: u32,
    /// Month files of the audit log kept (`admin-audit-retain-months`, 0 = every file; [`super::audit::DEFAULT_RETAIN_MONTHS`]).
    pub audit_retain_months: u32,
}

impl Default for AdminConfig {
    fn default() -> Self {
        AdminConfig {
            state: None,
            undo_secs: DEFAULT_UNDO_SECS,
            actions_per_minute: limits::ACTIONS_PER_MINUTE,
            actions_per_hour: limits::ACTIONS_PER_HOUR,
            audit_retain_months: super::audit::DEFAULT_RETAIN_MONTHS,
        }
    }
}

/// The verified store's ban table (the `Rankings` scope).
pub trait RankingsBans: Send {
    fn ban(&mut self, key: &[u8; 32], note: &str, unix_secs: i64) -> Result<(), String>;
    fn unban(&mut self, key: &[u8; 32]) -> Result<(), String>;
}

/// The store file's ban table, opened for each change (the verified service keeps its own connection to the file).
#[cfg(feature = "store")]
pub struct StoreRankings {
    pub path: PathBuf,
}

#[cfg(feature = "store")]
impl RankingsBans for StoreRankings {
    fn ban(&mut self, key: &[u8; 32], note: &str, unix_secs: i64) -> Result<(), String> {
        let mut s = crate::run_store::RunStore::open(&self.path, Default::default()).map_err(|e| e.to_string())?;
        s.ban(key, note, unix_secs).map(|_| ()).map_err(|e| e.to_string())
    }

    fn unban(&mut self, key: &[u8; 32]) -> Result<(), String> {
        let mut s = crate::run_store::RunStore::open(&self.path, Default::default()).map_err(|e| e.to_string())?;
        s.unban(key).map(|_| ()).map_err(|e| e.to_string())
    }
}

/// A 32-byte key as 64 hex digits in the state file.
mod hex32 {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(k: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&k.iter().map(|b| format!("{b:02x}")).collect::<String>())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<[u8; 32], D::Error> {
        let s = String::deserialize(d)?;
        super::parse_hex32(&s).ok_or_else(|| serde::de::Error::custom("a key is 64 hex digits"))
    }
}

pub(crate) fn parse_hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.is_ascii() {
        return None;
    }
    let mut k = [0u8; 32];
    for (i, b) in k.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(k)
}

/// The key's fingerprint as the logs and the protocol write it (lower case).
pub(crate) fn fp(key: &[u8; 32]) -> String {
    ob_net::player_key::fingerprint_of(key).to_ascii_lowercase()
}

/// An admin's ban.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AdminBan {
    #[serde(with = "hex32")]
    pub key: [u8; 32],
    pub scope: Scope,
    /// Unix ms; None: permanent.
    pub until_ms: Option<u64>,
    pub action: u64,
    pub by: Actor,
    pub reason: Reason,
    pub since_ms: u64,
}

/// An admin's mute of a key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct AdminMute {
    #[serde(with = "hex32")]
    pub key: [u8; 32],
    pub until_ms: u64,
    pub action: u64,
    pub by: Actor,
    pub reason: Reason,
    pub since_ms: u64,
    /// The name the key had when it was muted (shown in the list).
    pub name: Option<String>,
}

/// A mute of a connection without a key: it ends with the connection (not in the state file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ConnMute {
    pub since_conn_ms: u64,
    pub until_ms: u64,
    pub action: u64,
    pub by: Actor,
    pub reason: Reason,
    pub since_ms: u64,
    pub name: Option<String>,
}

/// One case: the moderation story of one key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Case {
    pub case: u32,
    #[serde(with = "hex32")]
    pub key: [u8; 32],
    pub last_name: String,
    pub opened_ms: u64,
    pub updated_ms: u64,
    pub open: bool,
    pub reports: u16,
    pub actions: u16,
    pub last_action: Option<u64>,
}

/// What an action took away or replaced, so its undo can put it back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Prior {
    Ban(AdminBan),
    Mute(AdminMute),
}

/// The undo bookkeeping of one action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ActionRec {
    pub seq: u64,
    pub act: Act,
    pub time_ms: u64,
    pub undo_until_ms: u64,
    pub target: AuditTarget,
    pub scope: Option<Scope>,
    pub case: Option<u32>,
    pub undone_by: Option<u64>,
    /// The entry the action removed (unban, unmute) or replaced (a ban or mute over an older one).
    pub prior: Option<Prior>,
}

/// Action records kept for undo (the oldest go first); an older action's undo is refused `NoSuchTarget`.
pub(crate) const KEPT_ACTIONS: usize = 4096;
/// Reports kept in memory for the `Reports` query and the cases.
pub(crate) const KEPT_REPORTS: usize = 500;

/// The state file's content.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct State {
    /// The file's format.
    pub v: u32,
    pub bans: Vec<AdminBan>,
    pub mutes: Vec<AdminMute>,
    pub cases: Vec<Case>,
    pub actions: Vec<ActionRec>,
    pub next_case: u32,
}

pub(crate) const STATE_VERSION: u32 = 1;

/// A token bucket on the hub's clock (µs) that says when it frees up.
#[derive(Clone, Debug)]
pub(crate) struct Tokens {
    cap: f64,
    per_us: f64,
    have: f64,
    at_us: u64,
}

impl Tokens {
    pub(crate) fn new(cap: u32, per_minute: u32, now: u64) -> Self {
        Tokens {
            cap: f64::from(cap.max(1)),
            per_us: f64::from(per_minute.max(1)) / 60e6,
            have: f64::from(cap.max(1)),
            at_us: now,
        }
    }

    fn refill(&mut self, now: u64) {
        let dt = now.saturating_sub(self.at_us) as f64;
        self.have = (self.have + dt * self.per_us).min(self.cap);
        self.at_us = self.at_us.max(now);
    }

    /// Ok, or the seconds until one token is there.
    pub(crate) fn ready(&mut self, now: u64) -> Result<(), u32> {
        self.refill(now);
        if self.have >= 1.0 {
            return Ok(());
        }
        Err((((1.0 - self.have) / self.per_us) / 1e6).ceil().max(1.0) as u32)
    }

    pub(crate) fn take(&mut self, now: u64) {
        self.refill(now);
        self.have = (self.have - 1.0).max(0.0);
    }
}

/// Who an operator is for its own rate limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum OperatorId {
    Local(u32),
    Key([u8; 32]),
    Server,
}

impl OperatorId {
    pub(crate) fn of(a: &Actor) -> Self {
        match a {
            Actor::Local { uid, .. } => OperatorId::Local(*uid),
            Actor::Key { key, .. } => OperatorId::Key(*key),
            Actor::Server => OperatorId::Server,
        }
    }
}

/// The moderation core's state (held by the hub).
pub struct Admin {
    pub(crate) cfg: AdminConfig,
    pub(crate) state: State,
    pub(crate) audit: Option<super::writer::SharedAudit>,
    /// The writer thread (the server's loop; [`crate::Hub::admin_start_writer`]): lines and state files go there.
    /// Without one (tests, a hub driven in-process) they are written in the caller's step.
    pub(crate) writer: Option<super::writer::Writer>,
    /// What waits on the writer's results, oldest first (they come back in this order).
    pub(crate) pending: VecDeque<super::core::Pending>,
    /// The audit chain's last check (`AuditVerify`).
    pub(crate) last_check: Option<AuditCheck>,
    pub(crate) rankings: Option<Box<dyn RankingsBans>>,
    pub(crate) conn_mutes: HashMap<u64, ConnMute>,
    pub(crate) reports: VecDeque<ReportRow>,
    pub(crate) report_seq: u64,
    pub(crate) per_operator: HashMap<OperatorId, Tokens>,
    pub(crate) server_actions: VecDeque<u64>,
    /// The hub's clock against the wall clock: (hub µs, Unix ms) at the last admin tick.
    pub(crate) clock: Option<(u64, u64)>,
    /// The last audit append failed / the last state write failed (health warnings).
    pub(crate) audit_failing: bool,
    pub(crate) state_failing: bool,
    pub(crate) events: Vec<AdminEvent>,
    /// The open connections' round-trip times now (the server's transport fills it; empty for a hub driven in-process).
    pub(crate) rtts: super::rtt::Rtts,
}

impl Default for Admin {
    fn default() -> Self {
        Admin::new(AdminConfig::default(), State { v: STATE_VERSION, next_case: 1, ..State::default() })
    }
}

impl Admin {
    fn new(cfg: AdminConfig, state: State) -> Self {
        Admin {
            cfg,
            state,
            audit: None,
            writer: None,
            pending: VecDeque::new(),
            last_check: None,
            rankings: None,
            rtts: Default::default(),
            conn_mutes: HashMap::new(),
            reports: VecDeque::new(),
            report_seq: 0,
            per_operator: HashMap::new(),
            server_actions: VecDeque::new(),
            clock: None,
            audit_failing: false,
            state_failing: false,
            events: Vec::new(),
        }
    }

    /// The admin state as the server starts: the state file read (a missing file is an empty state; one that does
    /// not read is an error naming the file and the reason, which stops the start). Entries that ran out while the
    /// server was off expire when the hub takes the state ([`crate::Hub::set_admin`]).
    pub fn open(cfg: AdminConfig) -> Result<Admin, String> {
        let state = match &cfg.state {
            Some(p) => read_state(p)?,
            None => None,
        };
        let state = state.unwrap_or(State { v: STATE_VERSION, next_case: 1, ..State::default() });
        Ok(Admin::new(cfg, state))
    }

    /// The audit log every action writes first. Without one every action is refused `AuditFailing`.
    pub fn with_audit(mut self, audit: Box<dyn super::audit::Audit>) -> Self {
        self.audit = Some(std::sync::Arc::new(std::sync::Mutex::new(audit)));
        self
    }

    /// The verified store's ban table (the `Rankings` scope); without one `Rankings` is `NoStore`.
    pub fn with_rankings(mut self, r: Box<dyn RankingsBans>) -> Self {
        self.rankings = Some(r);
        self
    }

    pub fn config(&self) -> &AdminConfig {
        &self.cfg
    }

    /// Writes the state file (when there is one). Failure is logged and shown as a health warning; the state in
    /// memory holds.
    pub(crate) fn save(&mut self) {
        let Some(path) = self.cfg.state.clone() else { return };
        if let Some(w) = &self.writer {
            // Off the loop: the text is made now (the state as it is), the writer thread puts it on disk.
            let r = match state_text(&self.state) {
                Ok(text) => {
                    if w.state(path.clone(), text) {
                        self.pending.push_back(super::core::Pending::State);
                        return;
                    }
                    Err("the writer thread is gone".to_string())
                }
                Err(e) => Err(e.to_string()),
            };
            self.state_written(r);
            return;
        }
        self.state_written(write_state(&path, &self.state).map_err(|e| e.to_string()));
    }

    /// A state file write's result: the health warning set or cleared, a failure logged once.
    pub(crate) fn state_written(&mut self, r: Result<(), String>) {
        let Some(path) = self.cfg.state.clone() else { return };
        match r {
            Ok(()) => {
                if self.state_failing {
                    log::info!("admin state {}: written again", path.display());
                }
                self.state_failing = false;
            }
            Err(e) => {
                if !self.state_failing {
                    log::warn!(
                        "admin state {}: {e} (the state in memory holds; the next change tries again)",
                        path.display()
                    );
                }
                self.state_failing = true;
            }
        }
    }

    /// A case's record by key.
    pub(crate) fn case_of(&self, key: &[u8; 32]) -> Option<&Case> {
        self.state.cases.iter().find(|c| c.key == *key)
    }

    /// The case of a key, opened (or reopened) now.
    pub(crate) fn touch_case(&mut self, key: &[u8; 32], name: Option<&str>, unix_ms: u64) -> u32 {
        self.touch_case_as(key, name, unix_ms, None)
    }

    /// [`Admin::touch_case`]; a new case takes the number `number` when given (one an action's line already named).
    pub(crate) fn touch_case_as(
        &mut self,
        key: &[u8; 32],
        name: Option<&str>,
        unix_ms: u64,
        number: Option<u32>,
    ) -> u32 {
        if let Some(c) = self.state.cases.iter_mut().find(|c| c.key == *key) {
            c.open = true;
            c.updated_ms = unix_ms;
            if let Some(n) = name {
                c.last_name = n.to_string();
            }
            return c.case;
        }
        let case = number.unwrap_or(self.state.next_case.max(1));
        self.state.next_case = self.state.next_case.max(case + 1);
        self.state.cases.push(Case {
            case,
            key: *key,
            last_name: name.unwrap_or_default().to_string(),
            opened_ms: unix_ms,
            updated_ms: unix_ms,
            open: true,
            reports: 0,
            actions: 0,
            last_action: None,
        });
        case
    }

    pub(crate) fn rec(&self, seq: u64) -> Option<&ActionRec> {
        self.state.actions.iter().find(|r| r.seq == seq)
    }

    pub(crate) fn push_rec(&mut self, r: ActionRec) {
        self.state.actions.push(r);
        let over = self.state.actions.len().saturating_sub(KEPT_ACTIONS);
        self.state.actions.drain(..over);
    }

    /// Which `undone_by` an audit line has (the log is never rewritten; the state remembers).
    pub(crate) fn undone_by(&self, seq: u64) -> Option<u64> {
        self.rec(seq).and_then(|r| r.undone_by)
    }

    pub(crate) fn with_undone(&self, mut r: AuditRow) -> AuditRow {
        r.undone_by = r.undone_by.or(self.undone_by(r.seq));
        r
    }

    /// The rate limits: Ok, or the limit and its seconds.
    pub(crate) fn limit_check(&mut self, who: &Actor, now_us: u64) -> Result<(), (Limit, u32)> {
        let hour = 3_600_000_000u64;
        while self.server_actions.front().is_some_and(|&t| now_us.saturating_sub(t) >= hour) {
            self.server_actions.pop_front();
        }
        if self.server_actions.len() >= self.cfg.actions_per_hour.max(1) as usize {
            let oldest = *self.server_actions.front().expect("not empty");
            let left = (oldest + hour).saturating_sub(now_us).div_ceil(1_000_000).max(1);
            return Err((Limit::ServerActions, left.min(u64::from(u32::MAX)) as u32));
        }
        let per_min = self.cfg.actions_per_minute;
        let t = self
            .per_operator
            .entry(OperatorId::of(who))
            .or_insert_with(|| Tokens::new(limits::ACTION_BURST, per_min, now_us));
        t.ready(now_us).map_err(|s| (Limit::OperatorActions, s))
    }

    pub(crate) fn limit_take(&mut self, who: &Actor, now_us: u64) {
        self.server_actions.push_back(now_us);
        if let Some(t) = self.per_operator.get_mut(&OperatorId::of(who)) {
            t.take(now_us);
        }
    }

    /// A chat report kept for the queries; returns its row.
    pub(crate) fn keep_report(&mut self, key: [u8; 32], lines: Vec<ReportLine>, unix_ms: u64) -> ReportRow {
        self.report_seq += 1;
        let row = ReportRow { seq: self.report_seq, time_ms: unix_ms, key, fp: fp(&key), lines };
        self.reports.push_back(row.clone());
        while self.reports.len() > KEPT_REPORTS {
            self.reports.pop_front();
        }
        if let Some(c) = self.state.cases.iter_mut().find(|c| c.key == key) {
            c.reports = c.reports.saturating_add(1);
        }
        row
    }

    /// Keys with an admin ban in this scope now.
    pub(crate) fn ban_of(&self, key: &[u8; 32], scope: Scope, unix_ms: u64) -> Option<&AdminBan> {
        self.state.bans.iter().find(|b| b.key == *key && b.scope == scope && b.until_ms.is_none_or(|u| u > unix_ms))
    }
}

pub(crate) fn read_state(path: &Path) -> Result<Option<State>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("admin state {}: {e}", path.display())),
    };
    let s: State = serde_json::from_str(&text).map_err(|e| {
        format!("admin state {}: {e} (the server writes this file itself; `ob-server admin state repair` rebuilds it from the audit log)", path.display())
    })?;
    if s.v != STATE_VERSION {
        return Err(format!(
            "admin state {}: format {} (this server reads format {STATE_VERSION})",
            path.display(),
            s.v
        ));
    }
    Ok(Some(s))
}

/// Writes the state atomically: a temporary file beside it (mode 0600), fsync, rename, fsync of the folder.
pub(crate) fn write_state(path: &Path, s: &State) -> std::io::Result<()> {
    write_state_text(path, &state_text(s)?)
}

/// The state file's text.
pub(crate) fn state_text(s: &State) -> std::io::Result<String> {
    serde_json::to_string(s).map_err(std::io::Error::other)
}

/// Writes a state file's text atomically ([`write_state`]; the writer thread's half).
pub(crate) fn write_state_text(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "moderation.json".into());
    let tmp = path.with_file_name(format!(".{name}.tmp"));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)?;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    Ok(())
}

/// Sorted for the `Cases` query: open first, then the newest change first.
pub(crate) fn case_order(a: &Case, b: &Case) -> std::cmp::Ordering {
    b.open.cmp(&a.open).then(b.updated_ms.cmp(&a.updated_ms)).then(a.case.cmp(&b.case))
}
