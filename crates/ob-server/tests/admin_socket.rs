//! The local admin socket end to end (#1079 L4): a same-user session (the peer is the server's own user: owner), the
//! hello's refusals, the session cap, the request budget, live updates, a slow reader that never holds the hub up,
//! the audit log's session lines, a dead leftover socket taken over and a live second server left alone, and folders
//! the server refuses (symlink, open to group writes). Another uid cannot be made in a test: the peer check is a pure
//! function tested with fixed credentials (`admin::socket` tests).
#![cfg(unix)]

use ob_net_proto::admin::*;
use ob_server::admin::socket::SocketConfig;
use ob_server::{Server, ServerHandle};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A short folder of the test's own (a socket path must stay under ~100 bytes): the user's runtime folder when there is
/// one, else the target's.
fn scratch(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let leaf = format!("ob-admin-{}-{}-{name}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
    let bases =
        [std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from), Some(PathBuf::from(env!("CARGO_TARGET_TMPDIR")))];
    for b in bases.into_iter().flatten() {
        let p = b.join(&leaf);
        if p.join("s/admin.sock").as_os_str().len() < 100 && std::fs::create_dir_all(&p).is_ok() {
            return p;
        }
    }
    panic!("no short folder for a socket");
}

fn start(sock: Option<SocketConfig>, audit: Option<&Path>) -> ServerHandle {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.discovery = None;
    s.admin_socket = sock;
    let mut a = ob_server::admin::Admin::open(ob_server::admin::AdminConfig::default()).unwrap();
    if let Some(p) = audit {
        a = a.with_audit(Box::new(ob_server::admin::audit::AuditLog::open(p).unwrap()));
    }
    s.admin = Some(a);
    s.start().expect("server starts")
}

struct Client {
    s: UnixStream,
    frames: ob_net_proto::codec::FrameReader,
}

impl Client {
    fn connect(p: &Path) -> Client {
        let s = UnixStream::connect(p).expect("connects");
        // Only ends a run that hangs: the welcome waits for the session's line in the audit log on disk, which a busy
        // disk holds up for tens of seconds.
        s.set_read_timeout(Some(Duration::from_secs(300))).unwrap();
        Client { s, frames: frame_reader(limits::MAX_FRAME) }
    }

    fn send(&mut self, m: &AdminUp) {
        self.s.write_all(&encode(m).unwrap()).unwrap();
    }

    /// The next message; None: the server closed the stream.
    fn recv(&mut self) -> Option<AdminDown> {
        let mut buf = [0u8; 8192];
        loop {
            if let Some(p) = self.frames.next_frame().unwrap() {
                return Some(decode_down(&p).expect("a valid message"));
            }
            match self.s.read(&mut buf) {
                Ok(0) => return None,
                Ok(n) => self.frames.push(&buf[..n]),
                Err(e) => panic!("no answer: {e}"),
            }
        }
    }

    /// The next answer, skipping live updates.
    fn answer(&mut self) -> AdminDown {
        loop {
            match self.recv().expect("an answer") {
                AdminDown::Event(_) => continue,
                a => return a,
            }
        }
    }

    fn hello(p: &Path) -> (Client, AdminDown) {
        let mut c = Client::connect(p);
        c.send(&AdminUp::Hello { version: ADMIN_VERSION, client: "test 1".into() });
        let w = c.recv().expect("a welcome");
        (c, w)
    }
}

fn cfg(dir: &Path) -> SocketConfig {
    SocketConfig::new(dir.join("s").join("admin.sock"))
}

#[test]
fn the_servers_own_user_is_owner_and_reads_live_numbers() {
    let dir = scratch("own");
    let audit = dir.join("audit").join("admin-audit.jsonl");
    std::fs::create_dir_all(audit.parent().unwrap()).unwrap();
    let c = cfg(&dir);
    let server = start(Some(c.clone()), Some(&audit));
    let path = server.admin_socket().expect("the socket is open").to_path_buf();
    assert_eq!(path, c.path);
    // The folder was made owner-only; the socket too.
    let m = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(m(path.parent().unwrap()), 0o700);
    assert_eq!(m(&path), 0o600);

    let (mut a, w) = Client::hello(&path);
    match w {
        AdminDown::Welcome { version, role, challenge, undo_secs, .. } => {
            assert_eq!(
                (version, role, challenge, undo_secs),
                (ADMIN_VERSION, Some(Role::Owner), None, DEFAULT_UNDO_SECS)
            );
        }
        other => panic!("{other:?}"),
    }
    // The transport fills what the hub does not know.
    std::thread::sleep(Duration::from_millis(1100));
    a.send(&AdminUp::Status { id: 7 });
    match a.answer() {
        AdminDown::Status { id: 7, health } => {
            assert!(health.uptime_s >= 1, "{health:?}");
            assert!(health.rss_mib > 0, "{health:?}");
            assert_eq!(health.rendezvous, Rendezvous::Off);
        }
        other => panic!("{other:?}"),
    }
    // A sign-in proof or a second hello is out of order on the socket; the session goes on.
    a.send(&AdminUp::Prove { key: [1; 32], sig: ob_net_proto::verified::Signature([2; 32], [3; 32]) });
    assert_eq!(a.answer(), AdminDown::Refused { id: None, why: AdminRefusal::OutOfOrder });
    a.send(&AdminUp::Hello { version: ADMIN_VERSION, client: "again".into() });
    assert_eq!(a.answer(), AdminDown::Refused { id: None, why: AdminRefusal::OutOfOrder });
    // Live health numbers, about twice a second at most.
    a.send(&AdminUp::Subscribe { id: 8, topics: topics::HEALTH });
    assert_eq!(a.answer(), AdminDown::Subscribed { id: 8, topics: topics::HEALTH });
    let t = Instant::now();
    let mut healths = 0;
    while t.elapsed() < Duration::from_millis(2600) {
        if let Some(AdminDown::Event(AdminEvent::Health(h))) = a.recv() {
            assert!(h.uptime_s >= 1);
            healths += 1;
        }
    }
    assert!((2..=7).contains(&healths), "{healths} health updates in 2.6 s");
    a.send(&AdminUp::Status { id: 9 });
    assert!(matches!(a.answer(), AdminDown::Status { id: 9, .. }));
    a.send(&AdminUp::Bye);
    loop {
        match a.recv() {
            None => break,
            Some(AdminDown::Event(_)) => continue,
            Some(other) => panic!("after Bye: {other:?}"),
        }
    }
    // The audit log has the session's open and close lines; the close line counts its reads (2 Status, 1 Subscribe).
    let t = Instant::now();
    let text = loop {
        let text: String = std::fs::read_dir(audit.parent().unwrap())
            .unwrap()
            .map(|e| std::fs::read_to_string(e.unwrap().path()).unwrap())
            .collect();
        if text.contains("session-close") || t.elapsed() > Duration::from_secs(5) {
            break text;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(text.contains("\"act\":\"session-open\""), "{text}");
    assert!(text.contains("\"act\":\"session-close\""), "{text}");
    assert!(text.contains("3 reads"), "{text}");
    assert!(text.contains("\"via\":\"local\""), "{text}");
    drop(server);
    // The stop removes its own socket.
    assert!(!path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_hello_is_checked_and_the_sessions_are_capped() {
    let dir = scratch("hello");
    let mut c = cfg(&dir);
    c.sessions = 1;
    let server = start(Some(c), None);
    let path = server.admin_socket().unwrap().to_path_buf();
    // Another version: refused with the server's, and closed.
    let mut old = Client::connect(&path);
    old.send(&AdminUp::Hello { version: ADMIN_VERSION + 1, client: "future".into() });
    assert_eq!(old.recv(), Some(AdminDown::Refused { id: None, why: AdminRefusal::Version { server: ADMIN_VERSION } }));
    assert_eq!(old.recv(), None);
    // A request before the hello: refused and closed.
    let mut early = Client::connect(&path);
    early.send(&AdminUp::Status { id: 3 });
    assert_eq!(early.recv(), Some(AdminDown::Refused { id: Some(3), why: AdminRefusal::OutOfOrder }));
    assert_eq!(early.recv(), None);
    // One session at most: the second is Busy, and a place frees when the first ends.
    let (mut first, w) = Client::hello(&path);
    assert!(matches!(w, AdminDown::Welcome { .. }));
    let (mut second, w) = Client::hello(&path);
    assert_eq!(w, AdminDown::Refused { id: None, why: AdminRefusal::Busy });
    assert_eq!(second.recv(), None);
    first.send(&AdminUp::Bye);
    assert_eq!(first.recv(), None);
    let t = Instant::now();
    loop {
        let (_c, w) = Client::hello(&path);
        if matches!(w, AdminDown::Welcome { .. }) {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "the place never freed");
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn requests_over_the_budget_are_refused_not_queued() {
    let dir = scratch("budget");
    let server = start(Some(cfg(&dir)), None);
    let (mut a, _) = Client::hello(server.admin_socket().unwrap());
    for id in 0..40 {
        a.send(&AdminUp::Status { id });
    }
    let mut limited = 0;
    for id in 0..40 {
        match a.answer() {
            AdminDown::Status { id: got, .. } => assert_eq!(got, id, "answers come in request order"),
            AdminDown::Refused { id: Some(got), why: AdminRefusal::RateLimited { limit: Limit::Requests, secs } } => {
                assert_eq!(got, id);
                assert!(secs >= 1);
                limited += 1;
            }
            other => panic!("{other:?}"),
        }
    }
    // A burst of 20 (and a few more refilled while the 40 went through).
    assert!((15..=20).contains(&limited), "{limited} refused");
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_slow_reader_does_not_stall_the_hub_or_other_sessions() {
    let dir = scratch("slow");
    let server = start(Some(cfg(&dir)), None);
    let path = server.admin_socket().unwrap().to_path_buf();
    // The slow one subscribes to everything and then sends requests without ever reading an answer or an update.
    let (mut slow, _) = Client::hello(&path);
    slow.send(&AdminUp::Subscribe { id: 1, topics: topics::ALL });
    slow.s.set_nonblocking(true).unwrap();
    let mut sent = 0u32;
    let frame = encode(&AdminUp::Sessions { id: 2, from: 0, n: 100 }).unwrap();
    // What the full socket did not take of a frame goes first next time, so the server only sees whole ones.
    let mut rest = &frame[..];
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(1) {
        match slow.s.write(rest) {
            Ok(n) if n < rest.len() => rest = &rest[n..],
            Ok(_) => {
                sent += 1;
                rest = &frame[..];
            }
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    assert!(sent > 0);
    // Meanwhile another session is answered promptly, time and again, and the game side keeps working.
    let (mut quick, _) = Client::hello(&path);
    for id in 0..15 {
        let t = Instant::now();
        quick.send(&AdminUp::Status { id });
        assert!(matches!(quick.answer(), AdminDown::Status { .. }));
        assert!(t.elapsed() < Duration::from_millis(500), "an answer took {:?}", t.elapsed());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(server.connections(), 0);
    drop(slow);
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dead_leftover_is_taken_over_and_a_live_server_is_left_alone() {
    let dir = scratch("left");
    let c = cfg(&dir);
    std::fs::create_dir_all(c.path.parent().unwrap()).unwrap();
    std::fs::set_permissions(c.path.parent().unwrap(), std::fs::Permissions::from_mode(0o700)).unwrap();
    // A socket a crashed server left: nobody answers on it.
    drop(std::os::unix::net::UnixListener::bind(&c.path).unwrap());
    assert!(c.path.exists());
    let first = start(Some(c.clone()), None);
    assert_eq!(first.admin_socket(), Some(c.path.as_path()));
    // A second server on the same path: the first answers there, so the second opens no socket (and still starts).
    let second = start(Some(c.clone()), None);
    assert_eq!(second.admin_socket(), None);
    drop(second);
    let (_a, w) = Client::hello(&c.path);
    assert!(matches!(w, AdminDown::Welcome { .. }), "the first server's socket is untouched");
    // Something that is not a socket is never removed.
    drop(first);
    std::fs::write(&c.path, b"not a socket").unwrap();
    let third = start(Some(c.clone()), None);
    assert_eq!(third.admin_socket(), None);
    assert_eq!(std::fs::read(&c.path).unwrap(), b"not a socket");
    drop(third);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unsafe_folder_keeps_the_socket_closed() {
    let dir = scratch("unsafe");
    // A folder others may write: refused (as SSH's StrictModes refuses it).
    let open = dir.join("open");
    std::fs::create_dir_all(&open).unwrap();
    std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
    let e = ob_server::admin::socket::open(&SocketConfig::new(open.join("admin.sock"))).err().expect("refused");
    assert!(e.contains("may write"), "{e}");
    assert!(!open.join("admin.sock").exists());
    // A symlink in the folder's place: refused, the link's target untouched.
    let real = dir.join("real");
    std::fs::create_dir_all(&real).unwrap();
    std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
    std::os::unix::fs::symlink(&real, dir.join("link")).unwrap();
    let e =
        ob_server::admin::socket::open(&SocketConfig::new(dir.join("link").join("admin.sock"))).err().expect("refused");
    assert!(e.contains("symbolic link"), "{e}");
    assert!(!real.join("admin.sock").exists());
    // The server still starts, without the socket.
    let server = start(Some(SocketConfig::new(open.join("admin.sock"))), None);
    assert_eq!(server.admin_socket(), None);
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_that_was_there_is_checked_and_never_changed() {
    use ob_server::admin::socket::{Group, check_existing_folder, fit_problem, open};
    use std::os::unix::fs::MetadataExt;
    let dir = scratch("keep");
    let gid = unsafe { libc::getegid() };
    let group = Group { name: "mine".into(), gid };
    let mode_of = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o7777;
    let mut c = cfg(&dir);
    c.group = Some(group.clone());
    // A folder of the operator's own (0700: the group cannot enter it) with admin-group: refused with what to set,
    // and left exactly as it was.
    let folder = c.path.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700)).unwrap();
    let e = open(&c).err().expect("refused");
    assert!(e.contains("was there before") && e.contains("chmod 750"), "{e}");
    assert_eq!(mode_of(&folder), 0o700, "the folder's mode is not touched");
    assert!(!c.path.exists());
    // The start itself says the same, before anything runs.
    assert!(check_existing_folder(&c).unwrap_err().contains("chmod 750"));
    // Set as the words say: it opens, and the folder keeps what the operator gave it.
    std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o750)).unwrap();
    assert!(check_existing_folder(&c).is_ok());
    let s = open(&c).expect("fits");
    assert_eq!(mode_of(&folder), 0o750);
    assert_eq!(std::fs::metadata(&folder).unwrap().gid(), gid);
    assert_eq!(mode_of(&c.path), 0o660, "the socket's own mode is as designed");
    drop(s);
    // Another group than the folder's: the words name the chgrp. (No other group can be made here: the check is pure.)
    let why = fit_problem(&c, &folder, 0o750, gid + 1).expect("another group");
    assert!(why.contains("chgrp mine") && why.contains("chmod") == false, "{why}");
    // With a watch group the folder must let everybody in.
    let mut w = c.clone();
    w.watch_group = Some(Group { name: "watch".into(), gid });
    assert!(fit_problem(&w, &folder, 0o750, gid).unwrap().contains("chmod 711"));
    assert!(fit_problem(&w, &folder, 0o711, gid).is_none());
    // No group: nothing is asked of an existing folder.
    assert!(fit_problem(&cfg(&dir), &folder, 0o700, gid + 1).is_none());
    // A folder the server makes itself gets the group and 0750.
    let fresh = SocketConfig { path: dir.join("made").join("admin.sock"), ..c.clone() };
    let s = open(&fresh).expect("made");
    assert_eq!(mode_of(fresh.path.parent().unwrap()), 0o750);
    assert_eq!(std::fs::metadata(fresh.path.parent().unwrap()).unwrap().gid(), gid);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}
