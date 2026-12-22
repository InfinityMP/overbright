//! The admin protocol's key way end to end (#1079 L6): no admin ALPN unless the operator turns it on (and only for
//! the addresses in `admin-from`), a key signing in with its role, a wrong key and a forged signature refused, a proof
//! replayed on a second connection refused, a revoked key's live session closed within 2 s, a lockout after 3 failed
//! sign-ins, only a small `Hello` and `Prove` before the proof, the remote session cap, and a player on the same port
//! unaffected while an operator is signed in.

use ob_admin::keys::{OperatorKey, keys_line, make};
use ob_admin::{Client, Error, RemoteWay, Way};
use ob_net::admin_remote::AdminLink;
use ob_net::{ClientEvent, ClientOptions, JoinRequest};
use ob_net_proto::admin::*;
use ob_net_proto::{Profile, ServerMsg};
use ob_server::admin::keys::KeyFile;
use ob_server::admin::remote::{Cidr, RemoteConfig};
use ob_server::{Server, ServerHandle};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn scratch(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "ob-admin-remote-{}-{}-{name}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A new operator key in `dir`, and its line for the keys file.
fn key(dir: &Path, name: &str, role: &str) -> (OperatorKey, PathBuf, String) {
    let (k, p) = make(Some(&dir.join(format!("{name}.key"))), None, name).unwrap();
    let line = keys_line(&k.public(), role, name);
    (k, p, line)
}

/// Writes the keys file (all at once, so the server never reads half of it).
fn write_keys(path: &Path, lines: &[&str]) {
    let tmp = path.with_extension("new");
    std::fs::write(&tmp, lines.join("\n") + "\n").unwrap();
    std::fs::rename(&tmp, path).unwrap();
}

fn start(dir: &Path, keys: Option<&Path>, from: Vec<Cidr>) -> ServerHandle {
    let mut s = Server::new(SocketAddr::new(LO, 0));
    s.discovery = None;
    s.max_per_ip = 32;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    let audit = ob_server::admin::audit::AuditLog::open(&dir.join("admin-audit.jsonl")).unwrap();
    s.admin = Some(
        ob_server::admin::Admin::open(ob_server::admin::AdminConfig::default()).unwrap().with_audit(Box::new(audit)),
    );
    s.admin_remote = keys.map(|k| RemoteConfig { keys: KeyFile::open(k).unwrap(), from });
    s.start().expect("server starts")
}

/// A test's turn: three run at once. The server closes a sign-in that takes longer than AUTH_TIMEOUT_SECS (5 s), and all
/// of them together on a loaded machine need that long for one.
struct Turn;

static RUNNING: (std::sync::Mutex<u32>, std::sync::Condvar) = (std::sync::Mutex::new(0), std::sync::Condvar::new());

fn turn() -> Turn {
    let free = |n: &mut u32| *n >= 3;
    let mut n = RUNNING.1.wait_while(RUNNING.0.lock().unwrap(), free).unwrap();
    *n += 1;
    Turn
}

impl Drop for Turn {
    fn drop(&mut self) {
        *RUNNING.0.lock().unwrap() -= 1;
        RUNNING.1.notify_one();
    }
}

/// Every audit line the server wrote in `dir`.
fn audit_text(dir: &Path) -> String {
    let mut out = String::new();
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().filter_map(Result::ok).map(|e| e.path()).collect();
    files.sort();
    for f in files {
        if f.file_name().unwrap().to_string_lossy().starts_with("admin-audit") {
            out.push_str(&std::fs::read_to_string(f).unwrap());
        }
    }
    out
}

fn way(h: &ServerHandle, key: &Path) -> Way {
    Way::Remote(RemoteWay { addr: h.local_addr().to_string(), pin: h.fingerprint().to_vec(), key: key.to_path_buf() })
}

/// A remote session spoken by hand: frames on the key way's stream.
struct Raw {
    link: AdminLink,
    frames: ob_net_proto::codec::FrameReader,
}

impl Raw {
    fn open(h: &ServerHandle) -> Raw {
        let link =
            AdminLink::connect(h.local_addr(), &h.fingerprint(), Duration::from_secs(10)).expect("the key way answers");
        link.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        Raw { link, frames: frame_reader(limits::MAX_FRAME) }
    }

    fn send(&mut self, m: &AdminUp) {
        self.link.write_all(&encode(m).unwrap()).unwrap();
    }

    /// The next message; None: the server ended the stream.
    fn recv(&mut self) -> Option<AdminDown> {
        let mut buf = [0u8; 8192];
        loop {
            if let Some(p) = self.frames.next_frame().unwrap() {
                return Some(decode_down(&p).expect("a valid message"));
            }
            match self.link.read(&mut buf) {
                Ok(0) | Err(_) => return None,
                Ok(n) => self.frames.push(&buf[..n]),
            }
        }
    }

    /// Hello, and the welcome's challenge.
    fn hello(&mut self) -> [u8; 32] {
        self.send(&AdminUp::Hello { version: ADMIN_VERSION, client: "test".into() });
        match self.recv() {
            Some(AdminDown::Welcome { role: None, challenge: Some(c), .. }) => c,
            other => panic!("not a key way's welcome: {other:?}"),
        }
    }

    /// `key`'s proof for `challenge` bound to `export` (this link's, or another's to replay).
    fn proof(&self, key: &OperatorKey, export: [u8; 32], challenge: [u8; 32]) -> AdminUp {
        let public = key.public();
        let sig = key.sign(&sign_in_message(&export, &self.link.server_cert_hash(), &challenge, &public));
        let (mut a, mut b) = ([0u8; 32], [0u8; 32]);
        a.copy_from_slice(&sig[..32]);
        b.copy_from_slice(&sig[32..]);
        AdminUp::Prove { key: public, sig: Signature(a, b) }
    }
}

fn refused(r: Result<Client, Error>) -> AdminRefusal {
    match r {
        Err(Error::Refused(w)) => w,
        other => panic!("not a refusal: {other:?}"),
    }
}

#[test]
fn no_admin_alpn_unless_turned_on_and_allowed() {
    let _turn = turn();
    let dir = scratch("off");
    let (_, _, line) = key(&dir, "lead", "moderate");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&line]);
    // Off (the default): the handshake has no admin ALPN to pick.
    let h = start(&dir, None, Vec::new());
    let e = AdminLink::connect(h.local_addr(), &h.fingerprint(), Duration::from_secs(10)).unwrap_err();
    assert!(e.to_string().contains("does not take operator keys"), "{e}");
    h.stop();
    // On, but this address is not in admin-from: the same.
    let h = start(&dir, Some(&keys), vec![Cidr::parse("192.0.2.0/24").unwrap()]);
    let e = AdminLink::connect(h.local_addr(), &h.fingerprint(), Duration::from_secs(10)).unwrap_err();
    assert!(e.to_string().contains("does not take operator keys"), "{e}");
    h.stop();
    // On, from an allowed address: offered.
    let h = start(&dir, Some(&keys), vec![Cidr::parse("127.0.0.0/8").unwrap()]);
    assert!(AdminLink::connect(h.local_addr(), &h.fingerprint(), Duration::from_secs(10)).is_ok());
    // Another certificate than the pinned one is refused.
    let e = AdminLink::connect(h.local_addr(), &[0x55; 16], Duration::from_secs(10)).unwrap_err();
    assert!(e.to_string().contains("certificate"), "{e}");
    // The words name both fingerprints, in the grouped form `--pin` reads back.
    let words = e.to_string();
    assert!(words.contains("pinned 5555-5555-5555-5555-5555-5555-5555-5555"), "{words}");
    let seen = ob_net::grouped_hex(&h.fingerprint());
    assert!(words.contains(&format!("the server showed {seen}")), "{words}");
    assert_eq!(ob_admin::client::parse_pin(&seen).unwrap(), h.fingerprint().to_vec());
    h.stop();
}

#[test]
fn a_key_signs_in_with_its_role() {
    let _turn = turn();
    let dir = scratch("roles");
    let (_, lead, l1) = key(&dir, "lead", "moderate");
    let (_, helper, l2) = key(&dir, "helper", "watch");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1, &l2]);
    let h = start(&dir, Some(&keys), Vec::new());
    let mut m = Client::connect(&way(&h, &lead), "test").expect("the moderator signs in");
    assert_eq!(m.role(), Role::Moderate);
    assert!(m.status().is_ok());
    // The owner's requests are the local socket's.
    assert_eq!(m.keys().unwrap_err(), Error::Refused(AdminRefusal::NotAllowed));
    let mut w = Client::connect(&way(&h, &helper), "test").expect("the helper signs in");
    assert_eq!(w.role(), Role::Watch);
    let reason = Reason::new(Category::Spam, "spam spam spam").unwrap();
    let kick = w.request(AdminUp::Kick { id: 0, target: Target::Key([7; 32]), reason });
    assert_eq!(kick.unwrap_err(), Error::Refused(AdminRefusal::NotAllowed));
    drop((m, w));
    h.stop();
    let log = audit_text(&dir);
    assert!(log.contains(r#""act":"session-open""#) && log.contains(r#""via":"key""#), "{log}");
    assert!(log.contains(r#""note":"lead""#), "{log}");
}

#[test]
fn a_wrong_key_or_a_forged_signature_is_refused() {
    let _turn = turn();
    let dir = scratch("wrong");
    let (lead_key, _, l1) = key(&dir, "lead", "moderate");
    let (_, stranger, _) = key(&dir, "stranger", "moderate");
    let (other_key, _, _) = key(&dir, "other", "moderate");
    let keys = dir.join("admin-keys");
    write_keys(
        &keys,
        &[&l1, "ed25519:0000000000000000000000000000000000000000000000000000000000000001 watch until=2000-01-01 old"],
    );
    let h = start(&dir, Some(&keys), Vec::new());
    // A key the file does not name.
    assert_eq!(refused(Client::connect(&way(&h, &stranger), "test")), AdminRefusal::BadProof);
    // The lead's key claimed, signed by another key.
    let mut r = Raw::open(&h);
    let c = r.hello();
    let forged = match r.proof(&other_key, r.link.export(), c) {
        AdminUp::Prove { sig, .. } => AdminUp::Prove { key: lead_key.public(), sig },
        _ => unreachable!(),
    };
    r.send(&forged);
    assert_eq!(r.recv(), Some(AdminDown::Refused { id: None, why: AdminRefusal::BadProof }));
    assert_eq!(r.recv(), None, "the connection ends");
    drop(r);
    h.stop();
    let log = audit_text(&dir);
    assert_eq!(log.matches(r#""act":"auth-failed""#).count(), 2, "{log}");
}

#[test]
fn an_expired_key_is_refused() {
    let _turn = turn();
    let dir = scratch("expired");
    let (k, kp, _) = key(&dir, "old", "moderate");
    let keys = dir.join("admin-keys");
    let line = format!("ed25519:{} moderate until=2001-01-01 old laptop", ob_admin::target::hex(&k.public()));
    write_keys(&keys, &[&line]);
    let h = start(&dir, Some(&keys), Vec::new());
    assert_eq!(refused(Client::connect(&way(&h, &kp), "test")), AdminRefusal::BadProof);
    h.stop();
}

#[test]
fn a_proof_replayed_on_a_second_connection_is_refused() {
    let _turn = turn();
    let dir = scratch("replay");
    let (lead, _, l1) = key(&dir, "lead", "moderate");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1]);
    let h = start(&dir, Some(&keys), Vec::new());
    let mut first = Raw::open(&h);
    let c1 = first.hello();
    let proof1 = first.proof(&lead, first.link.export(), c1);
    // The proof is good where it was made. It is sent first: a connection that has said hello and then waits more
    // than AUTH_TIMEOUT_SECS (5 s) for the proof is closed by the server, and on a loaded machine the two refusals
    // below can take that long.
    first.send(&proof1);
    assert_eq!(first.recv(), Some(AdminDown::SignedIn { role: Role::Moderate }));
    // The first connection's proof on a second connection (its own challenge differs, its TLS session too).
    let mut second = Raw::open(&h);
    let c2 = second.hello();
    assert_ne!(c1, c2, "every connection has its own challenge");
    second.send(&proof1);
    assert_eq!(second.recv(), Some(AdminDown::Refused { id: None, why: AdminRefusal::BadProof }));
    // The second connection's challenge signed with the first connection's exporter: not this TLS session's.
    let mut third = Raw::open(&h);
    let c3 = third.hello();
    let relayed = third.proof(&lead, first.link.export(), c3);
    third.send(&relayed);
    assert_eq!(third.recv(), Some(AdminDown::Refused { id: None, why: AdminRefusal::BadProof }));
    first.send(&AdminUp::Status { id: 1 });
    assert!(matches!(first.recv(), Some(AdminDown::Status { id: 1, .. })));
    // A second Prove on an open session is out of order.
    first.send(&proof1);
    assert_eq!(first.recv(), Some(AdminDown::Refused { id: None, why: AdminRefusal::OutOfOrder }));
    drop((first, second, third));
    h.stop();
}

#[test]
fn a_revoked_keys_live_session_closes_within_two_seconds() {
    let _turn = turn();
    let dir = scratch("revoke");
    let (_, lost, l1) = key(&dir, "lost laptop", "moderate");
    let (_, kept, l2) = key(&dir, "desk", "watch");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1, &l2]);
    let h = start(&dir, Some(&keys), Vec::new());
    let mut a = Client::connect(&way(&h, &lost), "test").expect("signs in");
    let mut b = Client::connect(&way(&h, &kept), "test").expect("signs in");
    assert!(a.status().is_ok() && b.status().is_ok());
    let t = Instant::now();
    write_keys(&keys, &[&l2]);
    let ended = loop {
        match a.next_event(Duration::from_millis(100)) {
            Ok(_) if t.elapsed() < Duration::from_secs(5) => {}
            Ok(_) => panic!("the revoked key's session is still open after 5 s"),
            Err(e) => break e,
        }
    };
    let took = t.elapsed();
    assert!(took < Duration::from_secs(2), "closed after {took:?}");
    assert!(matches!(ended, Error::Refused(AdminRefusal::BadProof) | Error::Closed), "{ended:?}");
    // The other key's session goes on; the revoked key cannot sign in again.
    assert!(b.status().is_ok());
    assert_eq!(refused(Client::connect(&way(&h, &lost), "test")), AdminRefusal::BadProof);
    // A role changed in the file ends that key's session too (it signs in again with the new role).
    let l2w = l2.replace(" watch ", " moderate ");
    let t = Instant::now();
    write_keys(&keys, &[&l2w]);
    loop {
        match b.next_event(Duration::from_millis(100)) {
            Ok(_) => assert!(t.elapsed() < Duration::from_secs(5), "still open"),
            Err(_) => break,
        }
    }
    assert_eq!(Client::connect(&way(&h, &kept), "test").unwrap().role(), Role::Moderate);
    drop((a, b));
    h.stop();
    let log = audit_text(&dir);
    assert!(log.contains(r#""act":"key-removed""#) && log.contains(r#""note":"lost laptop""#), "{log}");
}

#[test]
fn three_failed_sign_ins_lock_the_address_out() {
    let _turn = turn();
    let dir = scratch("lockout");
    let (_, lead, l1) = key(&dir, "lead", "moderate");
    let (_, stranger, _) = key(&dir, "stranger", "moderate");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1]);
    let h = start(&dir, Some(&keys), Vec::new());
    for _ in 0..limits::PROOF_FAILURES {
        assert_eq!(refused(Client::connect(&way(&h, &stranger), "test")), AdminRefusal::BadProof);
    }
    // Locked out now, even with a good key.
    match refused(Client::connect(&way(&h, &lead), "test")) {
        AdminRefusal::LockedOut { secs } => assert!(secs > 500 && secs <= limits::PROOF_LOCKOUT_SECS, "{secs}"),
        other => panic!("not locked out: {other:?}"),
    }
    // Another server's address is not this one's lockout: the lockout is per server and per address.
    h.stop();
}

/// Waits until the session thread's link is what `f` looks for.
fn link(l: &ob_admin::live::Live, what: &str, f: impl Fn(&ob_admin::live::Link) -> bool) -> ob_admin::live::Link {
    let t = Instant::now();
    loop {
        let now = l.snapshot().link;
        if f(&now) {
            return now;
        }
        assert!(t.elapsed() < Duration::from_secs(30), "never {what}: {now:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_window_with_a_refused_key_tries_once_and_locks_nobody_out() {
    let _turn = turn();
    use ob_admin::live::{Link, Live};
    let dir = scratch("window");
    let (_, lead, l1) = key(&dir, "lead", "watch");
    let (_, stranger, _) = key(&dir, "stranger", "moderate");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1]);
    let h = start(&dir, Some(&keys), Vec::new());
    let bad = Live::start(way(&h, &stranger), "test");
    let Link::Stopped { why } = link(&bad, "stopped", |l| matches!(l, Link::Stopped { .. })) else { unreachable!() };
    assert!(why.contains("does not accept this operator key") && why.contains("admin keys file"), "{why}");
    // A wrong pin stops too, and says what to do.
    let Way::Remote(mut r) = way(&h, &lead) else { unreachable!() };
    r.pin = vec![0x55; 16];
    let pin = Live::start(Way::Remote(r), "test");
    let Link::Stopped { why } = link(&pin, "stopped", |l| matches!(l, Link::Stopped { .. })) else { unreachable!() };
    assert!(why.contains("pinned 5555-") && why.contains("owner has confirmed"), "{why}");
    // Past the first three pauses (1, 2, 4 s) the server has seen one failed sign-in, and a good key still gets in.
    std::thread::sleep(Duration::from_secs(8));
    let good = Live::start(way(&h, &lead), "test");
    link(&good, "connected", |l| *l == Link::Connected);
    // Its role changed in the file: the server ends the session, and the window signs in again.
    write_keys(&keys, &[&l1.replace(" watch ", " moderate ")]);
    let t = Instant::now();
    while good.snapshot().welcome.is_none_or(|w| w.role != Role::Moderate) {
        assert!(t.elapsed() < Duration::from_secs(30), "{:?}", good.snapshot().link);
        std::thread::sleep(Duration::from_millis(50));
    }
    drop((bad, pin, good));
    h.stop();
    let log = audit_text(&dir);
    assert_eq!(log.matches(r#""act":"auth-failed""#).count(), 1, "{log}");
}

#[test]
fn a_window_waits_a_lockout_out() {
    let _turn = turn();
    use ob_admin::live::{Link, Live};
    let dir = scratch("waits");
    let (_, lead, l1) = key(&dir, "lead", "moderate");
    let (_, stranger, _) = key(&dir, "stranger", "moderate");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1]);
    let h = start(&dir, Some(&keys), Vec::new());
    for _ in 0..limits::PROOF_FAILURES {
        assert_eq!(refused(Client::connect(&way(&h, &stranger), "test")), AdminRefusal::BadProof);
    }
    let l = Live::start(way(&h, &lead), "test");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
    let Link::Waiting { until_ms, .. } = link(&l, "waiting", |l| matches!(l, Link::Waiting { .. })) else {
        unreachable!()
    };
    let secs = until_ms.saturating_sub(now) / 1000;
    assert!(secs > 500 && secs <= u64::from(limits::PROOF_LOCKOUT_SECS) + 30, "{secs}");
    std::thread::sleep(Duration::from_secs(3));
    assert!(matches!(l.snapshot().link, Link::Waiting { until_ms: u, .. } if u == until_ms), "nothing was tried");
    drop(l);
    h.stop();
}

#[test]
fn before_the_proof_only_a_small_hello_and_prove() {
    let _turn = turn();
    let dir = scratch("preauth");
    let (_, _, l1) = key(&dir, "lead", "moderate");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1]);
    let h = start(&dir, Some(&keys), Vec::new());
    // A request before the proof: closed without an answer.
    let mut r = Raw::open(&h);
    r.send(&AdminUp::Status { id: 1 });
    assert_eq!(r.recv(), None);
    // A request after the hello, instead of the proof: closed.
    let mut r = Raw::open(&h);
    r.hello();
    r.send(&AdminUp::Status { id: 1 });
    assert_eq!(r.recv(), None);
    drop(r);
    // A frame over PRE_AUTH_FRAME before the proof: closed (a fresh server: the two above count as failures).
    h.stop();
    let h = start(&dir, Some(&keys), Vec::new());
    let mut r = Raw::open(&h);
    let n = limits::PRE_AUTH_FRAME + 1;
    let mut big = (n as u16).to_le_bytes().to_vec();
    big.extend(std::iter::repeat_n(0u8, n));
    r.link.write_all(&big).unwrap();
    assert_eq!(r.recv(), None);
    drop(r);
    // A silent connection is closed after AUTH_TIMEOUT_SECS.
    let mut r = Raw::open(&h);
    let t = Instant::now();
    assert_eq!(r.recv(), None);
    let took = t.elapsed();
    assert!(took >= Duration::from_secs(4) && took < Duration::from_secs(9), "{took:?}");
    drop(r);
    h.stop();
}

#[test]
fn remote_sessions_are_capped() {
    let _turn = turn();
    let dir = scratch("cap");
    let (_, lead, l1) = key(&dir, "lead", "watch");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1]);
    let h = start(&dir, Some(&keys), Vec::new());
    let open: Vec<Client> =
        (0..limits::REMOTE_SESSIONS).map(|_| Client::connect(&way(&h, &lead), "test").expect("signs in")).collect();
    assert_eq!(refused(Client::connect(&way(&h, &lead), "test")), AdminRefusal::Busy);
    drop(open);
    // The places come back when the sessions end.
    let t = Instant::now();
    loop {
        match Client::connect(&way(&h, &lead), "test") {
            Ok(_) => break,
            Err(_) if t.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => panic!("{e:?}"),
        }
    }
    h.stop();
}

#[test]
fn a_player_on_the_same_port_is_unaffected() {
    let _turn = turn();
    let dir = scratch("player");
    let (_, lead, l1) = key(&dir, "lead", "moderate");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1]);
    let h = start(&dir, Some(&keys), Vec::new());
    let mut op = Client::connect(&way(&h, &lead), "test").expect("signs in");
    // A player joins with the long code while the operator is signed in, and the operator sees it.
    let opts = ClientOptions { build: "test".into(), ..ClientOptions::default() };
    let req = JoinRequest {
        room: "Lobby".into(),
        profile: Profile { name: "Racer".into(), car: 2, color: 0x336699 },
        resume: None,
    };
    let p = ob_net::Client::connect(&h.long_join_code(LO), req, opts).expect("client starts");
    let end = Instant::now() + Duration::from_secs(20);
    'joined: loop {
        assert!(Instant::now() < end, "the player did not join");
        for e in p.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Room(r)) if r.players.iter().any(|x| x.profile.name == "Racer") => {
                    break 'joined;
                }
                ClientEvent::Closed(why) => panic!("the player could not join: {why}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let players = op.players(&PlayerFilter { session: None, text: None, keyed_only: false }).unwrap();
    assert!(players.iter().any(|r| r.name == "Racer"), "{players:?}");
    drop((op, p));
    h.stop();
}

/// The players list shows the ping as it is now. It used to show the one measured when the player connected, for ever.
#[test]
fn the_ping_in_the_players_list_is_the_current_one() {
    let _turn = turn();
    let dir = scratch("ping");
    let (_, lead, l1) = key(&dir, "lead", "watch");
    let keys = dir.join("admin-keys");
    write_keys(&keys, &[&l1]);
    let h = start(&dir, Some(&keys), Vec::new());
    let mut op = Client::connect(&way(&h, &lead), "test").expect("signs in");
    // A link whose delay moves between 10 and 70 ms each way: the measured time follows it.
    let link = ob_net::LinkProfile { latency_ms: 40.0, jitter_ms: 30.0, ..ob_net::LinkProfile::perfect(7) };
    let opts = ClientOptions { build: "test".into(), link: Some(link), ..ClientOptions::default() };
    let req = JoinRequest {
        room: "Lobby".into(),
        profile: Profile { name: "Racer".into(), car: 2, color: 0x336699 },
        resume: None,
    };
    let p = ob_net::Client::connect(&h.long_join_code(LO), req, opts).expect("client starts");
    let mut seen = std::collections::BTreeSet::new();
    let end = Instant::now() + Duration::from_secs(60);
    while seen.len() < 3 {
        assert!(Instant::now() < end, "the ping never moved: {seen:?}");
        let _ = p.poll_events();
        let rows = op.players(&PlayerFilter { session: None, text: None, keyed_only: false }).unwrap();
        seen.extend(rows.iter().filter(|r| r.name == "Racer").map(|r| r.rtt_ms));
        std::thread::sleep(Duration::from_millis(200));
    }
    drop((op, p));
    h.stop();
}
