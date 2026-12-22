//! Fixtures: a recorded set of a server's answers, so Studio's Live page can be drawn and tested without a server
//! (`overbright-studio --shot … --workspace live --live-fixture FILE`). `ob-server admin record FILE` makes one from a
//! running server, which keeps the format honest: it is exactly what the client reads.
//!
//! The file is one JSON object ([`Fixture`]), written by serde from the protocol's own types
//! (`ob_net_proto::admin`) in their plain serde form, so it reads back exactly: an enum is `{"Variant":{…}}` (a unit
//! variant `"Variant"`), an `Option` is `null` or the value, a 32-byte key is an array of 32 numbers. `format` is
//! [`FORMAT`], `version` [`VERSION`] (a changed layout raises it; [`Fixture::load`] refuses another), `admin_version`
//! the protocol's version it was recorded with. Hand-made fixtures for pictures start from a recorded one.

use crate::Error;
use crate::client::{AuditPage, CaseDetail, Client, Welcome};
use crate::live::{Link, Snapshot};
use ob_net_proto::admin::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const FORMAT: &str = "overbright-admin-fixture";
pub const VERSION: u32 = 1;
/// How many players and cases get their detail recorded.
pub const DETAILS: usize = 50;
/// How many audit lines are recorded.
pub const AUDIT_LINES: usize = 200;

/// A server's answers at one moment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fixture {
    pub format: String,
    pub version: u32,
    pub admin_version: u16,
    /// When it was recorded, Unix ms.
    pub recorded_ms: u64,
    /// How the server was reached ("this machine").
    pub way: String,
    pub welcome: Welcome,
    pub health: Health,
    pub sessions: Vec<SessionRow>,
    pub players: Vec<PlayerRow>,
    /// The first [`DETAILS`] players in detail.
    pub player_details: Vec<PlayerDetail>,
    pub bans: Vec<BanRow>,
    pub mutes: Vec<MuteRow>,
    /// The newest [`AUDIT_LINES`] audit lines, newest first.
    pub audit: AuditPage,
    /// Newest first; empty when the server takes no reports.
    pub reports: Vec<ReportRow>,
    pub cases: Vec<CaseRow>,
    /// The first [`DETAILS`] cases in detail.
    pub case_details: Vec<CaseDetail>,
    /// The operator keys (the owner's role only; empty otherwise).
    pub keys: Vec<KeyRow>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Fixture {
    /// Reads everything a page shows from an open session.
    pub fn record(c: &mut Client, way: &str) -> Result<Fixture, Error> {
        let health = c.status()?;
        let sessions = c.sessions()?;
        let players = c.players(&PlayerFilter::default())?;
        let mut player_details = Vec::new();
        for p in players.iter().take(DETAILS) {
            let t = p.key.map_or(Target::Conn { conn: p.conn, since_ms: p.since_ms }, Target::Key);
            match c.player(t) {
                Ok(d) => player_details.push(d),
                // Left meanwhile.
                Err(Error::Refused(AdminRefusal::TargetLeft | AdminRefusal::NoSuchTarget)) => {}
                Err(e) => return Err(e),
            }
        }
        let bans = c.bans(None)?;
        let mutes = c.mutes()?;
        let audit = c.audit(AUDIT_LINES, None)?;
        let reports = c.reports()?;
        let cases = c.cases(false)?;
        let mut case_details = Vec::new();
        for k in cases.iter().take(DETAILS) {
            case_details.push(c.case(k.case)?);
        }
        let keys = match c.keys() {
            Ok(k) => k,
            Err(Error::Refused(AdminRefusal::NotAllowed)) => Vec::new(),
            Err(e) => return Err(e),
        };
        Ok(Fixture {
            format: FORMAT.into(),
            version: VERSION,
            admin_version: ADMIN_VERSION,
            recorded_ms: now_ms(),
            way: way.into(),
            welcome: c.welcome().clone(),
            health,
            sessions,
            players,
            player_details,
            bans,
            mutes,
            audit,
            reports,
            cases,
            case_details,
            keys,
        })
    }

    /// The fixture as JSON (one object, pretty-printed for people who start a hand-made one from it).
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }

    pub fn from_json(text: &str) -> Result<Fixture, String> {
        let f: Fixture = serde_json::from_str(text).map_err(|e| format!("not an admin fixture: {e}"))?;
        if f.format != FORMAT {
            return Err(format!("not an admin fixture (format '{}')", f.format));
        }
        if f.version != VERSION {
            return Err(format!("an admin fixture of format version {} (this program reads {VERSION})", f.version));
        }
        Ok(f)
    }

    pub fn load(path: &Path) -> Result<Fixture, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Fixture::from_json(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// What the Live page draws from it.
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            link: Link::Fixture,
            way: self.way.clone(),
            welcome: Some(self.welcome.clone()),
            health: Some(self.health.clone()),
            sessions: self.sessions.clone(),
            players: self.players.clone(),
            recent: self.audit.rows.iter().take(crate::live::RECENT).cloned().collect(),
            audit_checked: self.audit.checked.clone(),
            reports: self.reports.iter().take(crate::live::REPORTS).cloned().collect(),
            cases: self.cases.clone(),
            changes: 1,
            missed: 0,
            heard: None,
        }
    }
}
