//! A session on a background thread, for a window that must never wait on the network (Studio's Live page reads
//! [`Live::snapshot`] each frame, as its other pages read their jobs).
//!
//! The thread connects, subscribes to every topic, reads the lists once (the protocol's rule: a new subscriber reads
//! them after subscribing), then keeps the [`Snapshot`] up to date from the live updates. What updates do not carry is
//! read again every [`POLL`]: a player's ping and traffic, a session's age. On `Missed` (the server dropped updates
//! for a slow reader) the lists are read again. A lost session is opened again with a growing pause (1, 2, 4 … 15 s);
//! another admin version stops it for good (the words say which side to update), and so do a refused operator key and a
//! certificate other than the pinned one: each further try would count as a failed sign-in, and three of them lock the
//! whole address out, for the valid keys there too. While the server has locked the address out nothing is tried.
//!
//! Requests (actions, a player's detail, a case) go through [`Live::request`] and are answered on a channel; the
//! window polls it.

use crate::Error;
use crate::client::{AuditPage, Client, Way, Welcome};
use ob_net_proto::admin::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often the lists are read again for what live updates do not carry (ping, traffic, age).
pub const POLL: Duration = Duration::from_secs(2);
/// The newest audit lines a snapshot keeps.
pub const RECENT: usize = 50;
/// The newest reports a snapshot keeps.
pub const REPORTS: usize = 50;

/// The link's state, for the header's lamp (lime connected, amber connecting again, grey not connected).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Link {
    Connecting,
    Connected,
    /// Lost or not reached; trying again (`attempt` from 1).
    Reconnecting {
        why: String,
        attempt: u32,
    },
    /// The server has locked this address out after failed sign-ins: the next try is at `until_ms` (Unix ms).
    Waiting {
        why: String,
        until_ms: u64,
    },
    /// Given up (another admin version, a refused key, a wrong pin) or stopped.
    Stopped {
        why: String,
    },
    /// Drawn from a recorded fixture, no server.
    Fixture,
}

/// What the page shows.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub link: Link,
    /// How the server is reached ("this machine", "through ssh op@lakeside").
    pub way: String,
    pub welcome: Option<Welcome>,
    pub health: Option<Health>,
    pub sessions: Vec<SessionRow>,
    pub players: Vec<PlayerRow>,
    /// The newest audit lines, newest first (at most [`RECENT`]).
    pub recent: Vec<AuditRow>,
    pub audit_checked: Option<AuditCheck>,
    /// The newest reports, newest first (at most [`REPORTS`]).
    pub reports: Vec<ReportRow>,
    /// The cases, open first (read again with the other lists).
    pub cases: Vec<CaseRow>,
    /// Counts every change (a window redraws when it moved).
    pub changes: u64,
    /// Updates the server dropped for this session in all (each made the lists be read again).
    pub missed: u64,
    /// When the server was last heard (an answer or an update): what a window shows is as old as this.
    #[serde(skip)]
    pub heard: Option<Heard>,
}

/// A moment by both clocks: how long ago (never moved by a clock that is set) and at what time (Unix ms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Heard {
    pub at: Instant,
    pub unix_ms: u64,
}

impl Heard {
    pub fn now() -> Heard {
        Heard { at: Instant::now(), unix_ms: unix_ms() }
    }
}

/// A connected server that is silent for longer than this is shown as not answering. The lists are asked for every
/// [`POLL`], so three asks went without an answer.
pub const SILENT: Duration = Duration::from_secs(6);

impl Snapshot {
    pub fn new(way: String) -> Snapshot {
        Snapshot {
            link: Link::Connecting,
            way,
            welcome: None,
            health: None,
            sessions: Vec::new(),
            players: Vec::new(),
            recent: Vec::new(),
            audit_checked: None,
            reports: Vec::new(),
            cases: Vec::new(),
            changes: 0,
            missed: 0,
            heard: None,
        }
    }

    /// Takes one live update. Returns true when the lists must be read again (`Missed`).
    pub fn apply(&mut self, e: AdminEvent) -> bool {
        self.changes += 1;
        match e {
            AdminEvent::Health(h) => self.health = Some(h),
            AdminEvent::Joined(row) => match self.players.iter_mut().find(|p| p.conn == row.conn) {
                Some(p) => *p = row,
                None => self.players.push(row),
            },
            AdminEvent::Left { conn } => self.players.retain(|p| p.conn != conn),
            AdminEvent::Session(row) => match self.sessions.iter_mut().find(|s| s.id == row.id) {
                Some(s) => *s = row,
                None => self.sessions.push(row),
            },
            AdminEvent::SessionEnded(id) => self.sessions.retain(|s| s.id != id),
            AdminEvent::Action(row) => {
                if let Some(of) = row.undo_of {
                    if let Some(r) = self.recent.iter_mut().find(|r| r.seq == of) {
                        r.undone_by = Some(row.seq);
                    }
                }
                if !self.recent.iter().any(|r| r.seq == row.seq) {
                    self.recent.insert(0, row);
                    self.recent.truncate(RECENT);
                }
            }
            AdminEvent::Report(r) => {
                self.reports.insert(0, r);
                self.reports.truncate(REPORTS);
            }
            AdminEvent::Missed(n) => {
                self.missed += u64::from(n);
                return true;
            }
        }
        false
    }
}

enum Cmd {
    Request(AdminUp, mpsc::Sender<Result<AdminDown, Error>>),
}

/// A session on its own thread (or a fixture's snapshot). Dropping it ends the session.
pub struct Live {
    shared: Arc<Mutex<Snapshot>>,
    tx: Option<mpsc::Sender<Cmd>>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Live {
    /// Starts the session thread. Nothing connects before this is called (the page's "not connected" state).
    pub fn start(way: Way, client: &str) -> Live {
        let shared = Arc::new(Mutex::new(Snapshot::new(way.words())));
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let (s2, st2, client) = (shared.clone(), stop.clone(), client.to_string());
        let thread = std::thread::Builder::new()
            .name("ob-admin-live".into())
            .spawn(move || run(way, &client, &s2, &rx, &st2))
            .ok();
        Live { shared, tx: Some(tx), stop, thread }
    }

    /// A snapshot recorded earlier (`--live-fixture FILE`): no thread, no server; requests are refused.
    pub fn from_snapshot(s: Snapshot) -> Live {
        Live { shared: Arc::new(Mutex::new(s)), tx: None, stop: Arc::new(AtomicBool::new(true)), thread: None }
    }

    /// The latest snapshot (a copy; cheap enough for one a frame at the lists' sizes).
    pub fn snapshot(&self) -> Snapshot {
        self.shared.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Whether the snapshot changed since `changes` (to skip the copy).
    pub fn changed_since(&self, changes: u64) -> bool {
        self.shared.lock().unwrap_or_else(|p| p.into_inner()).changes != changes
    }

    /// Whether requests reach a server (false for a fixture's snapshot).
    pub fn answers_requests(&self) -> bool {
        self.tx.is_some()
    }

    /// Sends a request; its answer (or why not) comes on the returned channel. The id is set by the session.
    pub fn request(&self, up: AdminUp) -> mpsc::Receiver<Result<AdminDown, Error>> {
        let (tx, rx) = mpsc::channel();
        match &self.tx {
            Some(t) => {
                if let Err(mpsc::SendError(Cmd::Request(_, back))) = t.send(Cmd::Request(up, tx)) {
                    let _ = back.send(Err(Error::Closed));
                }
            }
            None => {
                let _ = tx.send(Err(Error::Connect("a recorded fixture answers no requests".into())));
            }
        }
        rx
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn set(shared: &Mutex<Snapshot>, f: impl FnOnce(&mut Snapshot)) {
    let mut s = shared.lock().unwrap_or_else(|p| p.into_inner());
    f(&mut s);
    s.changes += 1;
}

/// Answers every waiting request with `e`.
fn refuse_all(rx: &mpsc::Receiver<Cmd>, e: &Error) {
    while let Ok(Cmd::Request(_, back)) = rx.try_recv() {
        let _ = back.send(Err(e.clone()));
    }
}

/// Sleeps `d` in small steps, answering requests with `e`, until `stop`.
fn pause(d: Duration, rx: &mpsc::Receiver<Cmd>, stop: &AtomicBool, e: &Error) {
    let until = Instant::now() + d;
    while Instant::now() < until && !stop.load(Ordering::Relaxed) {
        refuse_all(rx, e);
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What the session thread does after `e`.
#[derive(Debug, PartialEq, Eq)]
enum Next {
    /// Trying again cannot help, or does harm: stop, and say what to do.
    Stop(String),
    /// Locked out: nothing is sent for this long.
    Wait(Duration),
    /// Try again after the growing pause.
    Again,
}

/// `open`: the session was signed in. The server ends one with the words of a refused key when the key's line changed;
/// it may be good with its new role, so that is tried once.
fn next(e: &Error, open: bool) -> Next {
    if let Some(what) = e.advice().filter(|_| !open) {
        return Next::Stop(format!("{} {what}", e.words()));
    }
    match e {
        Error::Version { .. } => Next::Stop(e.words()),
        // A second more than the server says, so the try does not come in its last moment.
        Error::Refused(AdminRefusal::LockedOut { secs }) => Next::Wait(Duration::from_secs(u64::from(*secs) + 1)),
        _ => Next::Again,
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn run(way: Way, client: &str, shared: &Mutex<Snapshot>, rx: &mpsc::Receiver<Cmd>, stop: &AtomicBool) {
    let mut attempt = 0u32;
    while !stop.load(Ordering::Relaxed) {
        let mut open = false;
        let e = match Client::connect(&way, client) {
            Ok(c) => {
                attempt = 0;
                open = true;
                match session(c, shared, rx, stop) {
                    Ok(()) => return,
                    Err(e) => e,
                }
            }
            Err(e) => e,
        };
        match next(&e, open) {
            Next::Stop(why) => {
                set(shared, |s| s.link = Link::Stopped { why });
                while !stop.load(Ordering::Relaxed) {
                    pause(Duration::from_millis(200), rx, stop, &e);
                }
                return;
            }
            Next::Wait(d) => {
                attempt = 0;
                let until_ms = unix_ms() + d.as_millis() as u64;
                set(shared, |s| s.link = Link::Waiting { why: e.words(), until_ms });
                pause(d, rx, stop, &e);
                continue;
            }
            Next::Again => {}
        }
        attempt += 1;
        set(shared, |s| s.link = Link::Reconnecting { why: e.words(), attempt });
        let wait = Duration::from_secs((1u64 << (attempt - 1).min(4)).min(15));
        pause(wait, rx, stop, &e);
    }
    set(shared, |s| s.link = Link::Stopped { why: "stopped".into() });
}

/// Reads the lists again (after subscribing, after `Missed`, on the poll).
fn reread(c: &mut Client, shared: &Mutex<Snapshot>, audit: bool) -> Result<(), Error> {
    let health = c.status()?;
    let sessions = c.sessions()?;
    let players = c.players(&PlayerFilter::default())?;
    let page = if audit { Some(c.audit(RECENT, None)?) } else { None };
    let cases = c.cases(false).unwrap_or_default();
    set(shared, |s| {
        s.health = Some(health);
        s.sessions = sessions;
        s.players = players;
        s.cases = cases;
        s.heard = Some(Heard::now());
        if let Some(AuditPage { rows, checked, .. }) = page {
            s.recent = rows;
            s.audit_checked = checked;
        }
    });
    Ok(())
}

fn session(mut c: Client, shared: &Mutex<Snapshot>, rx: &mpsc::Receiver<Cmd>, stop: &AtomicBool) -> Result<(), Error> {
    let w = c.welcome().clone();
    set(shared, |s| s.welcome = Some(w));
    c.subscribe(topics::ALL)?;
    reread(&mut c, shared, true)?;
    let reports = c.reports().unwrap_or_default();
    set(shared, |s| {
        s.reports = reports.into_iter().take(REPORTS).collect();
        s.link = Link::Connected;
    });
    let mut polled = Instant::now();
    loop {
        if stop.load(Ordering::Relaxed) {
            c.bye();
            return Ok(());
        }
        while let Ok(Cmd::Request(up, back)) = rx.try_recv() {
            let r = c.request(up);
            let broken = matches!(r, Err(Error::Closed | Error::Io(_) | Error::Timeout | Error::Protocol(_)));
            let e = r.as_ref().err().cloned();
            let _ = back.send(r);
            if broken {
                return Err(e.unwrap_or(Error::Closed));
            }
        }
        if let Some(e) = c.next_event(Duration::from_millis(100))? {
            let mut again = false;
            set(shared, |s| {
                again = s.apply(e);
                s.heard = Some(Heard::now());
            });
            if again {
                reread(&mut c, shared, true)?;
            }
        }
        if polled.elapsed() >= POLL {
            polled = Instant::now();
            reread(&mut c, shared, false)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_key_and_a_wrong_pin_stop_and_a_lockout_is_waited_out() {
        for e in [
            Error::Refused(AdminRefusal::BadProof),
            Error::WrongPin("pinned 1, showed 2".into()),
            Error::Version { server: 9 },
        ] {
            let Next::Stop(why) = next(&e, false) else { panic!("{e:?} is tried again") };
            assert!(why.starts_with(&e.words()), "{why}");
        }
        assert_eq!(next(&Error::Refused(AdminRefusal::LockedOut { secs: 600 }), false), Next::Wait(Duration::from_secs(601)));
        for e in [Error::Closed, Error::Timeout, Error::Connect("x".into()), Error::Refused(AdminRefusal::Busy)] {
            assert_eq!(next(&e, false), Next::Again, "{e:?}");
        }
        assert_eq!(next(&Error::Refused(AdminRefusal::BadProof), true), Next::Again, "the key's role changed");
    }
}
