//! A slow audit log never holds the players up (#1079): the server writes its admin audit lines (and the state file)
//! on a thread of their own, so while an action's line takes seconds to reach the disk, players still join and play;
//! only the admin waits for the answer. The write-ahead rule holds: the action is applied once its line is written,
//! and a line that cannot be written refuses the action (`AuditFailing`) and changes nothing.
#![cfg(unix)]

use ob_admin::{Client as AdminClient, Way};
use ob_net::{Client as NetClient, ClientEvent, ClientOptions, JoinCode, JoinRequest};
use ob_net_proto::admin::{AdminRefusal, AuditRow, Category, HealthWarning, PlayerFilter, Reason, Target};
use ob_net_proto::{Profile, ServerMsg};
use ob_server::admin::audit::{Anchor, Audit, AuditError, MemoryAudit, Verified};
use ob_server::admin::socket::SocketConfig;
use ob_server::{Server, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long one audit line takes to "reach the disk".
const SLOW: Duration = Duration::from_secs(3);

/// An audit log on a very slow disk: every append sleeps first. `fail` makes appends fail as a full disk does.
#[derive(Clone, Default)]
struct SlowAudit {
    inner: Arc<Mutex<MemoryAudit>>,
    delay_ms: Arc<AtomicU64>,
    fail: Arc<AtomicBool>,
}

impl SlowAudit {
    fn lines(&self) -> Vec<AuditRow> {
        self.inner.lock().unwrap().rows.clone()
    }
}

impl Audit for SlowAudit {
    fn append(&mut self, row: AuditRow) -> Result<AuditRow, AuditError> {
        std::thread::sleep(Duration::from_millis(self.delay_ms.load(Ordering::Relaxed)));
        let mut m = self.inner.lock().unwrap();
        m.fail = self.fail.load(Ordering::Relaxed);
        m.append(row)
    }
    fn failing(&self) -> bool {
        self.inner.lock().unwrap().failing()
    }
    fn next_seq(&self) -> u64 {
        self.inner.lock().unwrap().next_seq()
    }
    fn head(&self) -> Option<Anchor> {
        self.inner.lock().unwrap().head()
    }
    fn page(&self, before_seq: Option<u64>, n: usize, target: Option<&[u8; 32]>) -> Result<Vec<AuditRow>, AuditError> {
        self.inner.lock().unwrap().page(before_seq, n, target)
    }
    fn find(&self, seq: u64) -> Result<Option<AuditRow>, AuditError> {
        self.inner.lock().unwrap().find(seq)
    }
    fn all(&self) -> Result<Vec<AuditRow>, AuditError> {
        self.inner.lock().unwrap().all()
    }
    fn verify(&self, anchors: &[Anchor], now_ms: u64) -> Verified {
        self.inner.lock().unwrap().verify(anchors, now_ms)
    }
    fn tick(&mut self, now_ms: u64) {
        self.inner.lock().unwrap().tick(now_ms)
    }
}

/// A short folder of the test's own (a socket path must stay under ~100 bytes).
fn scratch(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let leaf = format!("ob-aol-{}-{}-{name}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
    let bases =
        [std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from), Some(PathBuf::from(env!("CARGO_TARGET_TMPDIR")))];
    for b in bases.into_iter().flatten() {
        let p = b.join(&leaf);
        if p.join("admin.sock").as_os_str().len() < 80 && std::fs::create_dir_all(&p).is_ok() {
            return p;
        }
    }
    panic!("no short folder for a socket");
}

fn start(dir: &std::path::Path, audit: &SlowAudit) -> (ServerHandle, JoinCode) {
    let _ = env_logger::builder().is_test(true).filter_level(log::LevelFilter::Info).try_init();
    let mut srv = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    srv.max_per_ip = 32;
    srv.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    srv.admin_socket = Some(SocketConfig::new(dir.join("admin.sock")));
    let cfg = ob_server::admin::AdminConfig { state: Some(dir.join("moderation.json")), ..Default::default() };
    srv.admin = Some(ob_server::admin::Admin::open(cfg).unwrap().with_audit(Box::new(audit.clone())));
    let h = srv.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
}

struct Bot {
    c: NetClient,
    player: Option<u32>,
    closed: Option<String>,
}

impl Bot {
    fn join(code: &JoinCode, name: &str) -> Bot {
        let req =
            JoinRequest { room: "r".into(), profile: Profile { name: name.into(), car: 2, color: 1 }, resume: None };
        let opts = ClientOptions { build: "test".into(), ..ClientOptions::default() };
        Bot { c: NetClient::connect(code, req, opts).expect("client starts"), player: None, closed: None }
    }
    fn poll(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { player, .. }) => self.player = Some(player),
                ClientEvent::Closed(why) => self.closed = Some(why.to_string()),
                _ => {}
            }
        }
    }
    /// Polls until joined; how long it took (None: not within `limit`).
    fn joined_within(&mut self, limit: Duration) -> Option<Duration> {
        let t = Instant::now();
        while t.elapsed() < limit {
            self.poll();
            if self.player.is_some() {
                return Some(t.elapsed());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }
}

fn reason() -> Reason {
    Reason::new(Category::Abuse, "slurs in the lobby chat").unwrap()
}

#[test]
fn a_slow_audit_log_holds_up_the_admin_not_the_players() {
    let dir = scratch("slow");
    let audit = SlowAudit::default();
    let (server, code) = start(&dir, &audit);
    let mut ann = Bot::join(&code, "ann");
    ann.joined_within(Duration::from_secs(20)).expect("ann joins");
    // From here every audit line takes seconds.
    audit.delay_ms.store(SLOW.as_millis() as u64, Ordering::Relaxed);
    let sock = server.admin_socket().expect("the socket is open").to_path_buf();
    let (tx, rx) = std::sync::mpsc::channel();
    let admin = std::thread::spawn(move || {
        // The session's open line is slow too: the welcome does not wait for it, the next request does.
        let mut c = AdminClient::connect(&Way::Socket(sock), "slow test").expect("admin session");
        let row = c.players(&PlayerFilter::default()).unwrap().into_iter().find(|p| p.name == "ann").expect("ann");
        tx.send(()).unwrap();
        let t = Instant::now();
        let done = c.act(ob_net_proto::admin::AdminUp::Mute {
            id: 0,
            target: Target::Conn { conn: row.conn, since_ms: row.since_ms },
            for_secs: 600,
            reason: reason(),
        });
        let took = t.elapsed();
        let mutes = c.mutes().unwrap();
        (done, took, mutes)
    });
    rx.recv().unwrap();
    // The mute's line is being written now (for seconds). A new player joins meanwhile, without waiting for it.
    std::thread::sleep(Duration::from_millis(200));
    let mut bob = Bot::join(&code, "bob");
    let took = bob.joined_within(Duration::from_secs(20)).expect("bob joins");
    assert!(took < SLOW / 2, "bob's join waited for the admin's audit line: {took:?}");
    let (done, admin_took, mutes) = admin.join().unwrap();
    let done = done.expect("the mute is done");
    // The admin's answer came only once the line was written.
    assert!(admin_took >= SLOW - Duration::from_millis(300), "answered before its line was written: {admin_took:?}");
    let lines = audit.lines();
    let line = lines.iter().find(|r| r.seq == done.action).expect("the mute's line");
    assert_eq!(line.act, ob_net_proto::admin::Act::Mute);
    assert_eq!(mutes.len(), 1, "the mute holds once written");
    // Lines stay in order: start, session-open, then the mute.
    let acts: Vec<_> = lines.iter().map(|r| r.act).collect();
    assert_eq!(&acts[..3], &[ob_net_proto::admin::Act::Start, ob_net_proto::admin::Act::SessionOpen, ob_net_proto::admin::Act::Mute], "{acts:?}");
    assert!(lines.windows(2).all(|w| w[1].seq == w[0].seq + 1));
    ann.poll();
    bob.poll();
    assert!(ann.closed.is_none() && bob.closed.is_none(), "{:?} {:?}", ann.closed, bob.closed);
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_audit_line_that_cannot_be_written_refuses_the_action_and_changes_nothing() {
    let dir = scratch("fail");
    let audit = SlowAudit::default();
    let (server, code) = start(&dir, &audit);
    let mut ann = Bot::join(&code, "ann");
    ann.joined_within(Duration::from_secs(20)).expect("ann joins");
    let sock = server.admin_socket().expect("the socket is open").to_path_buf();
    let mut c = AdminClient::connect(&Way::Socket(sock), "fail test").expect("admin session");
    let row = c.players(&PlayerFilter::default()).unwrap().into_iter().find(|p| p.name == "ann").expect("ann");
    audit.delay_ms.store(500, Ordering::Relaxed);
    audit.fail.store(true, Ordering::Relaxed);
    let before = audit.lines().len();
    let r = c.act(ob_net_proto::admin::AdminUp::Kick {
        id: 0,
        target: Target::Conn { conn: row.conn, since_ms: row.since_ms },
        reason: reason(),
    });
    match r {
        Err(ob_admin::Error::Refused(AdminRefusal::AuditFailing)) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(audit.lines().len(), before, "nothing written");
    assert!(c.status().unwrap().warnings.contains(&HealthWarning::AuditWriteFailing));
    std::thread::sleep(Duration::from_millis(300));
    ann.poll();
    assert!(ann.closed.is_none(), "the kick did not happen: {:?}", ann.closed);
    assert_eq!(c.players(&PlayerFilter::default()).unwrap().len(), 1);
    // The disk works again: the next action goes through and the warning clears.
    audit.fail.store(false, Ordering::Relaxed);
    let done = c
        .act(ob_net_proto::admin::AdminUp::Kick {
            id: 0,
            target: Target::Conn { conn: row.conn, since_ms: row.since_ms },
            reason: reason(),
        })
        .expect("the kick goes through");
    assert_eq!(done.affected, 1);
    assert!(!c.status().unwrap().warnings.contains(&HealthWarning::AuditWriteFailing));
    let t = Instant::now();
    while ann.closed.is_none() && t.elapsed() < Duration::from_secs(10) {
        ann.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(ann.closed.is_some(), "ann is kicked");
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
