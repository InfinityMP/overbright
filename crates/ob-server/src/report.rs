//! Report to the operator (#761): a player's Report on another player sends that player's key and its last few chat
//! lines to the place the operator configured (`report-log`, a file; `report-url`, a web address on this machine or the
//! operator's own network). Nothing is kept or sent otherwise.
//!
//! - **Off unless the operator turns it on.** With neither `report-log` nor `report-url` set the server keeps no line
//!   of chat at all (it relays and forgets, as before) and a Report does nothing.
//! - **What is kept while it is on**: per player key, its own last `report-lines` lines (default 5, at most
//!   [`MAX_LINES`]) and when each was said, in memory only, for [`KEEP_US`] after its last line; then it is forgotten.
//!   Nothing of a player who never said anything is kept.
//! - **What a report holds**: the reported key (in full and as its fingerprint) and that key's kept lines with how many
//!   seconds before the report each was said. Never the reporter, never a name, an address, the place, or another
//!   player's words. The sink adds the time the report was written.
//! - **Spoofing**: the reporter names a player number only. The lines come from the server's own copy of what it
//!   relayed, never from the reporter, so a report cannot put words in anybody's mouth.
//! - **Abuse**: a reporter must have proven a key on its connection, be in the same room, world instance or lobby as
//!   the reported player (or have been, for a player who just left), and may report each key once per [`KEEP_US`]
//!   and at most [`REPORTER_BURST`] keys per [`REPORTER_WINDOW_US`]. The whole server writes at most
//!   [`SERVER_PER_MINUTE`] reports a minute, and the sink drops reports when its queue is full rather than slow the
//!   server down. A refused report is not answered (no protocol message says why), so a reporter learns nothing.
//!
//! The wire message is [`ob_net_proto::ClientMsg::ChatReport`] (protocol version 6, number 37), offered with the
//! feature bit [`ob_net_proto::features::REPORT`] only when reports are on; [`crate::Hub::report_chat`] is the server's
//! side of it.

use crate::hub::{Bucket, ConnId, Hub};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::PathBuf;
use std::time::Duration;

/// The most lines a report holds (`report-lines` is clamped to it).
pub const MAX_LINES: usize = 20;
/// How long the server keeps a key's lines after its last line, and how long a reporter's report of one key holds.
pub const KEEP_US: u64 = 10 * 60 * 1_000_000;
/// Keys one reporter may report per [`REPORTER_WINDOW_US`].
pub const REPORTER_BURST: f64 = 3.0;
pub const REPORTER_WINDOW_US: u64 = 10 * 60 * 1_000_000;
/// Reports the whole server writes per minute.
pub const SERVER_PER_MINUTE: f64 = 20.0;
/// Reports waiting for the sink; more are dropped.
pub const SINK_QUEUE: usize = 32;
/// Keys whose lines are kept at once (the oldest go first): far above any server's players.
pub const MAX_KEPT_KEYS: usize = 4096;
/// The place of a line said in the Server Lobby (#774), as a room's name is a room line's. A control character leads it,
/// so no room's name is ever this.
pub(crate) const HUB_PLACE: &str = "\u{0}hub";

/// Where reports go (`report-log`, `report-url`, `report-lines`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportConfig {
    /// A file each report is appended to as one line of JSON (made readable by the server's user only).
    pub log: Option<PathBuf>,
    /// An `http://` address on this machine or the operator's own network each report is posted to as JSON.
    pub url: Option<ReportUrl>,
    /// The lines of the reported key a report holds (1 to [`MAX_LINES`]).
    pub lines: usize,
}

impl Default for ReportConfig {
    fn default() -> Self {
        ReportConfig { log: None, url: None, lines: 5 }
    }
}

impl ReportConfig {
    /// Reports are on: the operator named somewhere for them.
    pub fn on(&self) -> bool {
        self.log.is_some() || self.url.is_some()
    }

    /// What the server does with reports, in one line (`--check-config`).
    pub fn describe(&self) -> String {
        if !self.on() {
            return "chat reports: off (no chat line is kept)".to_string();
        }
        let mut to = Vec::new();
        if let Some(p) = &self.log {
            to.push(format!("file {}", p.display()));
        }
        if let Some(u) = &self.url {
            to.push(u.to_string());
        }
        format!("chat reports: on, the reported key and its last {} line(s) to {}", self.lines, to.join(" and "))
    }
}

/// A report's web address: plain `http://` to a host on this machine or a private network (a relay the operator runs).
/// A public host is refused: a report would cross the internet unencrypted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportUrl {
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl std::fmt::Display for ReportUrl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.host.contains(':') {
            write!(f, "http://[{}]:{}{}", self.host, self.port, self.path)
        } else {
            write!(f, "http://{}:{}{}", self.host, self.port, self.path)
        }
    }
}

fn private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
        IpAddr::V6(v) => v.is_loopback() || (v.segments()[0] & 0xfe00) == 0xfc00 || (v.segments()[0] & 0xffc0) == 0xfe80,
    }
}

impl ReportUrl {
    /// Reads `http://HOST[:PORT][/PATH]`; HOST is `localhost` or an address on this machine or a private network.
    pub fn parse(s: &str) -> Result<ReportUrl, String> {
        let rest = s
            .strip_prefix("http://")
            .ok_or_else(|| format!("report-url '{s}': write it as http://HOST:PORT/PATH (https is not spoken: run a relay on this machine)"))?;
        let (hostport, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        if path.chars().any(|c| c.is_control() || c == ' ') {
            return Err(format!("report-url '{s}': the path may not hold spaces or control characters"));
        }
        let (host, port) = if let Some(h) = hostport.strip_prefix('[') {
            let (h, p) = h.split_once(']').ok_or_else(|| format!("report-url '{s}': an IPv6 address needs its closing ']'"))?;
            (h.to_string(), p.strip_prefix(':').unwrap_or(""))
        } else {
            match hostport.rsplit_once(':') {
                Some((h, p)) => (h.to_string(), p),
                None => (hostport.to_string(), ""),
            }
        };
        let port = if port.is_empty() { 80 } else { port.parse().map_err(|_| format!("report-url '{s}': '{port}' is not a port"))? };
        let local = host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().is_ok_and(private_ip);
        if !local {
            return Err(format!(
                "report-url '{s}': '{host}' is not this machine or a private network; reports are not sent unencrypted over the internet (run a relay here and name it)"
            ));
        }
        Ok(ReportUrl { host, port, path: path.to_string() })
    }
}

/// One line of the reported key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportedLine {
    /// Whole seconds between the line and the report.
    pub secs_before: u64,
    pub text: String,
}

/// A report as the sink writes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatReport {
    pub key: [u8; 32],
    /// Oldest first.
    pub lines: Vec<ReportedLine>,
}

impl ChatReport {
    /// The report as one line of JSON; `unix_secs` is when it was written.
    pub fn json(&self, unix_secs: u64) -> String {
        let hex: String = self.key.iter().map(|b| format!("{b:02x}")).collect();
        let lines: Vec<String> = self
            .lines
            .iter()
            .map(|l| format!("{{\"secs_before\":{},\"text\":\"{}\"}}", l.secs_before, json_escape(&l.text)))
            .collect();
        format!(
            "{{\"chat_report\":1,\"time\":{unix_secs},\"key\":\"{hex}\",\"fingerprint\":\"{}\",\"lines\":[{}]}}",
            ob_net::player_key::fingerprint_of(&self.key),
            lines.join(",")
        )
    }
}

fn json_escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                o.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => o.push(c),
        }
    }
    o
}

/// What became of a Report (tests and the log; the reporter is never told).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportOutcome {
    /// Queued for the sink.
    Queued,
    /// The operator configured no place for reports.
    Off,
    /// The reporter's connection has no proven key, or is in no room.
    NoKey,
    /// The reporter named itself (by number or by key).
    Itself,
    /// The reported player is not (and was not just now) where the reporter is.
    NotHere,
    /// The reported key said nothing the server kept.
    NothingSaid,
    /// This reporter reported this key already.
    Repeated,
    /// The reporter's allowance is spent.
    TooFast,
    /// The server's allowance is spent.
    ServerBusy,
}

/// One key's kept lines.
struct Kept {
    /// The player number the key last spoke as, and where.
    player: u32,
    place: String,
    lines: VecDeque<(u64, String)>,
    last_us: u64,
}

struct Reporter {
    bucket: Bucket,
    /// Keys it reported, and when.
    reported: Vec<([u8; 32], u64)>,
    last_us: u64,
}

/// The Hub's report state.
pub(crate) struct Reports {
    kept: HashMap<[u8; 32], Kept>,
    reporters: HashMap<[u8; 32], Reporter>,
    server: Option<Bucket>,
    queue: Vec<ChatReport>,
}

impl Reports {
    pub(crate) fn new() -> Reports {
        Reports { kept: HashMap::new(), reporters: HashMap::new(), server: None, queue: Vec::new() }
    }

    /// Forgets what is older than [`KEEP_US`].
    pub(crate) fn tick(&mut self, now: u64) {
        self.kept.retain(|_, k| now.saturating_sub(k.last_us) <= KEEP_US);
        self.reporters.retain(|_, r| now.saturating_sub(r.last_us) <= REPORTER_WINDOW_US.max(KEEP_US));
    }

    /// Lines kept for `key` (tests).
    pub(crate) fn kept_lines(&self, key: &[u8; 32]) -> usize {
        self.kept.get(key).map_or(0, |k| k.lines.len())
    }
}

impl Hub {
    /// A line the server relayed: kept for a report when reports are on, else nothing is kept.
    pub(crate) fn report_note(&mut self, pid: u32, key: [u8; 32], place: &str, text: &str, now: u64) {
        let cfg = &self.cfg.reports;
        if !cfg.on() {
            return;
        }
        let max = cfg.lines.clamp(1, MAX_LINES);
        let kept = &mut self.reports.kept;
        if !kept.contains_key(&key) && kept.len() >= MAX_KEPT_KEYS {
            if let Some(oldest) = kept.iter().min_by_key(|(_, k)| k.last_us).map(|(k, _)| *k) {
                kept.remove(&oldest);
            }
        }
        let k = kept.entry(key).or_insert_with(|| Kept { player: pid, place: String::new(), lines: VecDeque::new(), last_us: now });
        k.player = pid;
        k.place = place.to_string();
        k.last_us = now;
        k.lines.push_back((now, text.to_string()));
        while k.lines.len() > max {
            k.lines.pop_front();
        }
    }

    /// Lines kept for a key (tests).
    pub fn report_kept_lines(&self, key: &[u8; 32]) -> usize {
        self.reports.kept_lines(key)
    }

    /// Reports waiting for the sink (the server hands them on after every event).
    pub fn take_reports(&mut self) -> Vec<ChatReport> {
        std::mem::take(&mut self.reports.queue)
    }

    /// The connection's player and where it is, with its proven key: its room, or the Server Lobby ([`HUB_PLACE`]) for
    /// a member in the lobby screen.
    fn reporter_of(&self, cid: ConnId) -> Option<(u32, String, [u8; 32])> {
        let key = self.conns.get(&cid)?.key?;
        if let Some(pid) = self.players.iter().find(|(_, p)| p.conn == cid).map(|(&id, _)| id) {
            let place = self.players.get(&pid)?.room.clone();
            return Some((pid, place, key));
        }
        let id = self.hub_viewer_id(cid)?;
        Some((id, HUB_PLACE.to_string(), key))
    }

    /// The connection of player `id` when it is in `place` now (a room, or the lobby screen for [`HUB_PLACE`]).
    fn conn_in_place(&self, id: u32, place: &str) -> Option<ConnId> {
        if place == HUB_PLACE {
            self.hub_viewer_conn(id)
        } else {
            self.players.get(&id).filter(|p| p.room == place).map(|p| p.conn)
        }
    }

    /// Report: the player on connection `cid` reports player `target`. The server's side of the game's Report
    /// ([`ob_net_proto::ClientMsg::ChatReport`]). Nothing is sent unless every check holds.
    pub fn report_chat(&mut self, cid: ConnId, target: u32, now: u64) -> ReportOutcome {
        if !self.cfg.reports.on() {
            return ReportOutcome::Off;
        }
        let Some((pid, place, my_key)) = self.reporter_of(cid) else { return ReportOutcome::NoKey };
        if target == pid {
            return ReportOutcome::Itself;
        }
        // The target's key: the one it proved where the reporter is now, else the key last heard as that number here.
        let live = self.conn_in_place(target, &place).and_then(|c| self.conns.get(&c)).and_then(|c| c.key);
        let key = match live {
            Some(k) => k,
            None => match self.reports.kept.iter().find(|(_, k)| k.player == target && k.place == place) {
                Some((k, _)) => *k,
                None => {
                    return if self.conn_in_place(target, &place).is_some() {
                        ReportOutcome::NothingSaid
                    } else {
                        ReportOutcome::NotHere
                    };
                }
            },
        };
        if key == my_key {
            return ReportOutcome::Itself;
        }
        let Some(kept) = self.reports.kept.get(&key).filter(|k| !k.lines.is_empty()) else {
            return ReportOutcome::NothingSaid;
        };
        let lines: Vec<ReportedLine> = kept
            .lines
            .iter()
            .map(|(at, t)| ReportedLine { secs_before: now.saturating_sub(*at) / 1_000_000, text: t.clone() })
            .collect();
        let r = self.reports.reporters.entry(my_key).or_insert_with(|| Reporter {
            bucket: Bucket::new(REPORTER_BURST, REPORTER_BURST * 1e6 / REPORTER_WINDOW_US as f64, now),
            reported: Vec::new(),
            last_us: now,
        });
        r.reported.retain(|(_, at)| now.saturating_sub(*at) <= KEEP_US);
        if r.reported.iter().any(|(k, _)| *k == key) {
            return ReportOutcome::Repeated;
        }
        if !r.bucket.peek(now) {
            return ReportOutcome::TooFast;
        }
        let server = self.reports.server.get_or_insert_with(|| Bucket::new(SERVER_PER_MINUTE, SERVER_PER_MINUTE / 60.0, now));
        if !server.take(now) {
            log::warn!("chat report: the server's allowance of {SERVER_PER_MINUTE} a minute is spent; one dropped");
            return ReportOutcome::ServerBusy;
        }
        let r = self.reports.reporters.get_mut(&my_key).expect("made above");
        r.bucket.take(now);
        r.reported.push((key, now));
        r.last_us = now;
        log::info!("chat report about {} queued ({} line(s))", ob_net::player_key::fingerprint_of(&key), lines.len());
        self.admin_report(key, &lines, now);
        self.reports.queue.push(ChatReport { key, lines });
        ReportOutcome::Queued
    }
}

/// Writes reports where the operator said, on a thread of its own so a slow file or relay never holds the server up.
pub struct ReportSink {
    tx: std::sync::mpsc::SyncSender<ChatReport>,
    /// Reports written (handed to the file and the address) and dropped for a full queue (the admin's health, #1079).
    written: std::sync::Arc<std::sync::atomic::AtomicU64>,
    dropped: std::sync::atomic::AtomicU64,
}

impl ReportSink {
    /// `None` when reports are off: then nothing is started and nothing can be written.
    pub fn start(cfg: &ReportConfig) -> Option<ReportSink> {
        if !cfg.on() {
            return None;
        }
        let (tx, rx) = std::sync::mpsc::sync_channel::<ChatReport>(SINK_QUEUE);
        let cfg = cfg.clone();
        let written = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let written2 = written.clone();
        std::thread::Builder::new()
            .name("ob-report".into())
            .spawn(move || {
                for r in rx {
                    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    write_report(&cfg, &r, now);
                    written2.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            })
            .ok()?;
        Some(ReportSink { tx, written, dropped: std::sync::atomic::AtomicU64::new(0) })
    }

    /// Reports written and dropped since the start.
    pub fn counts(&self) -> (u64, u64) {
        use std::sync::atomic::Ordering::Relaxed;
        (self.written.load(Relaxed), self.dropped.load(Relaxed))
    }

    /// Hands a report on; dropped (with a log line) when the queue is full.
    pub fn push(&self, r: ChatReport) {
        if self.tx.try_send(r).is_err() {
            self.dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            log::warn!("chat report dropped: the report queue is full");
        }
    }
}

/// Writes one report to the file and posts it to the address, as configured.
pub fn write_report(cfg: &ReportConfig, r: &ChatReport, unix_secs: u64) {
    let line = r.json(unix_secs);
    if let Some(path) = &cfg.log {
        if let Err(e) = append_private(path, &line) {
            log::warn!("chat report: cannot write {}: {e}", path.display());
        }
    }
    if let Some(url) = &cfg.url {
        if let Err(e) = post(url, &line) {
            log::warn!("chat report: {url}: {e}");
        }
    }
}

fn append_private(path: &std::path::Path, line: &str) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    let mut f = o.open(path)?;
    f.write_all(format!("{line}\n").as_bytes())
}

/// Posts `body` as JSON; an answer that is not 2xx is an error.
pub fn post(url: &ReportUrl, body: &str) -> Result<(), String> {
    let addr = (url.host.as_str(), url.port)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .find(|a| private_ip(a.ip()))
        .ok_or("the host is not on this machine or a private network")?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok();
    s.set_write_timeout(Some(Duration::from_secs(5))).ok();
    let host = if url.host.contains(':') { format!("[{}]", url.host) } else { url.host.clone() };
    let req = format!(
        "POST {} HTTP/1.1\r\nHost: {host}:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\nUser-Agent: ob-server\r\n\r\n{body}",
        url.path,
        url.port,
        body.len()
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut head = [0u8; 64];
    let n = s.read(&mut head).map_err(|e| e.to_string())?;
    let status = String::from_utf8_lossy(&head[..n]);
    let code = status.split(' ').nth(1).unwrap_or("");
    if code.starts_with('2') { Ok(()) } else { Err(format!("the relay answered '{}'", status.lines().next().unwrap_or(""))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_must_stay_on_this_machine_or_a_private_network() {
        assert_eq!(ReportUrl::parse("http://127.0.0.1:8080/r").unwrap(), ReportUrl { host: "127.0.0.1".into(), port: 8080, path: "/r".into() });
        assert_eq!(ReportUrl::parse("http://localhost").unwrap().port, 80);
        assert_eq!(ReportUrl::parse("http://[::1]:9/x").unwrap().host, "::1");
        assert!(ReportUrl::parse("http://192.168.1.4:80/").is_ok());
        assert!(ReportUrl::parse("https://127.0.0.1/").is_err(), "https is not spoken");
        assert!(ReportUrl::parse("http://example.com/hook").is_err(), "a public host");
        assert!(ReportUrl::parse("http://8.8.8.8/hook").is_err());
        assert!(ReportUrl::parse("http://127.0.0.1/a b").is_err());
        assert!(ReportUrl::parse("http://127.0.0.1:x/").is_err());
    }

    #[test]
    fn a_report_is_one_line_of_json_with_the_key_and_lines_only() {
        let r = ChatReport { key: [0xAB; 32], lines: vec![ReportedLine { secs_before: 3, text: "a \"q\" \\ \u{7}".into() }] };
        let j = r.json(1_700_000_000);
        assert!(!j.contains('\n'));
        assert!(j.starts_with("{\"chat_report\":1,\"time\":1700000000,\"key\":\"abab"), "{j}");
        assert!(j.contains("\"text\":\"a \\\"q\\\" \\\\ \\u0007\""), "{j}");
        assert!(j.contains("\"fingerprint\":\""));
    }
}
