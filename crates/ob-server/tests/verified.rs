//! The verified-play server over real QUIC on loopback (#730): sign-in with a per-server key, a forged signature and a
//! signature replayed on another connection refused, a duplicate run stored once, the size cap and the rate limits.

use ob_net::player_key::{KeyStore, PlayerKey};
use ob_net::verified::{VpConnection, VpError, connect, connect_idle};
use ob_net_proto::verified::*;
use ob_server::run_store::RunStore;
use ob_server::verified::{VerifiedHandle, VerifiedServer, VpConfig};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const WAIT: Duration = Duration::from_secs(5);

fn start(cfg: VpConfig) -> VerifiedHandle {
    let mut s = VerifiedServer::new(SocketAddr::new(LO, 0));
    s.config = cfg;
    s.start(RunStore::in_memory(cfg.store).unwrap()).expect("server starts")
}

fn relaxed() -> VpConfig {
    VpConfig { connect_burst: 1000, connects_per_minute: 60_000, ..VpConfig::default() }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

fn run_file(n: u32, pad: usize) -> Vec<u8> {
    format!("OBSIM 1 schema=ob.run/1.2\nT {n}\n{}END\n", "x".repeat(pad)).into_bytes()
}

async fn open(h: &VerifiedHandle) -> VpConnection {
    connect(h.local_addr(), Some(h.fingerprint()), None, WAIT).await.expect("connects")
}

fn refused(r: Result<impl std::fmt::Debug, VpError>) -> VpRefusal {
    match r {
        Err(VpError::Refused(r)) => r,
        other => panic!("expected a refusal, got {other:?}"),
    }
}

#[test]
fn a_player_signs_in_with_a_key_made_for_this_server_and_kept() {
    let h = start(relaxed());
    let dir = std::env::temp_dir().join(format!("ob-vp-keys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = KeyStore::new(&dir);
    rt().block_on(async {
        let mut c = open(&h).await;
        assert_eq!(c.max_run(), relaxed().max_run);
        let key = store.key_for(&c.server_cert_hash()).unwrap();
        assert!(c.sign_in(&key, "Ann").await.unwrap(), "a new player");
        c.close().await;
        let mut c = open(&h).await;
        let again = store.key_for(&c.server_cert_hash()).unwrap();
        assert_eq!(again.public(), key.public());
        assert!(!c.sign_in(&again, "Ann").await.unwrap(), "the same player");
        c.close().await;
    });
    assert_eq!(h.shared().store().players().unwrap(), 1);
    // Another server, another key.
    let h2 = start(relaxed());
    rt().block_on(async {
        let c = open(&h2).await;
        assert_ne!(store.key_for(&c.server_cert_hash()).unwrap().public(), store.key_for(&[0; 32]).unwrap().public());
        c.close().await;
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_forged_signature_is_refused() {
    let h = start(relaxed());
    rt().block_on(async {
        let mut c = open(&h).await;
        let me = PlayerKey::generate().unwrap();
        let victim = PlayerKey::generate().unwrap();
        // Claims the victim's key, signs with its own.
        let sig = Signature::from_bytes(&me.sign(&c.sign_in_message(&victim.public()).unwrap()));
        c.send(&VpUp::SignIn { key: victim.public(), name: "Eve".into(), sig }).await.unwrap();
        assert_eq!(c.recv().await.unwrap(), VpDown::Refused(VpRefusal::BadSignature));
        assert!(c.recv().await.is_err(), "the server closed the connection");
    });
    assert_eq!(h.shared().store().players().unwrap(), 0);
}

#[test]
fn a_signature_replayed_on_another_connection_is_refused() {
    let h = start(relaxed());
    rt().block_on(async {
        let key = PlayerKey::generate().unwrap();
        let a = open(&h).await;
        let mut b = open(&h).await;
        // What A's owner signed, taken (by someone who saw it) to B.
        let sig = Signature::from_bytes(&key.sign(&a.sign_in_message(&key.public()).unwrap()));
        assert_ne!(a.sign_in_message(&key.public()).unwrap(), b.sign_in_message(&key.public()).unwrap());
        b.send(&VpUp::SignIn { key: key.public(), name: "Ann".into(), sig }).await.unwrap();
        assert_eq!(b.recv().await.unwrap(), VpDown::Refused(VpRefusal::BadSignature));
        // On its own connection the same signature is good.
        let mut a = a;
        a.send(&VpUp::SignIn { key: key.public(), name: "Ann".into(), sig }).await.unwrap();
        assert_eq!(a.recv().await.unwrap(), VpDown::SignedIn { new_player: true });
        a.close().await;
    });
}

#[test]
fn a_signature_made_for_another_server_is_refused() {
    let (h1, h2) = (start(relaxed()), start(relaxed()));
    rt().block_on(async {
        let key = PlayerKey::generate().unwrap();
        let mut c1 = open(&h1).await;
        let mut c2 = open(&h2).await;
        // A server in the middle would sign in at the real one with what its own client signed: another certificate.
        let m1 = c1.sign_in_message(&key.public()).unwrap();
        let sig = Signature::from_bytes(&key.sign(&m1));
        c2.send(&VpUp::SignIn { key: key.public(), name: "Ann".into(), sig }).await.unwrap();
        assert_eq!(c2.recv().await.unwrap(), VpDown::Refused(VpRefusal::BadSignature));
        c1.send(&VpUp::SignIn { key: key.public(), name: "Ann".into(), sig }).await.unwrap();
        assert_eq!(c1.recv().await.unwrap(), VpDown::SignedIn { new_player: true });
    });
}

#[test]
fn a_duplicate_run_is_stored_once_and_a_large_one_is_refused_without_ending_the_connection() {
    let cfg = VpConfig { max_run: 64 * 1024, ..relaxed() };
    let h = start(cfg);
    let run = run_file(1, 40_000);
    rt().block_on(async {
        let (ann, bob) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
        let mut a = open(&h).await;
        a.sign_in(&ann, "Ann").await.unwrap();
        let r1 = a.submit_run(&ann, &run).await.unwrap();
        assert!(r1.new);
        let r2 = a.submit_run(&ann, &run).await.unwrap();
        assert_eq!((r2.hash, r2.new), (r1.hash, false));
        let mut b = open(&h).await;
        b.sign_in(&bob, "Bob").await.unwrap();
        assert!(!b.submit_run(&bob, &run).await.unwrap().new);
        assert_eq!(h.shared().store().submitters(&r1.hash).unwrap(), vec![ann.public(), bob.public()]);
        // Over the cap: refused before a byte is sent, and the connection goes on.
        assert_eq!(refused(a.submit_run(&ann, &run_file(2, 70_000)).await), VpRefusal::TooLarge { max: 64 * 1024 });
        assert_eq!(refused(a.submit_run(&ann, b"just some bytes").await), VpRefusal::NotARun);
        assert!(a.submit_run(&ann, &run_file(3, 10)).await.unwrap().new);
        a.close().await;
        b.close().await;
    });
    let st = h.shared().store();
    assert_eq!(st.runs().unwrap(), 2);
    assert_eq!(st.players().unwrap(), 2);
}

#[test]
fn rate_limits_refuse_floods_of_messages_runs_and_connections() {
    let cfg = VpConfig {
        message_burst: 6,
        messages_per_minute: 6,
        submit_burst: 2,
        submits_per_hour: 2,
        connect_burst: 4,
        connects_per_minute: 1,
        ..VpConfig::default()
    };
    let h = start(cfg);
    rt().block_on(async {
        let k = PlayerKey::generate().unwrap();
        let mut c = open(&h).await;
        c.sign_in(&k, "Ann").await.unwrap();
        c.submit_run(&k, &run_file(1, 0)).await.unwrap();
        c.submit_run(&k, &run_file(2, 0)).await.unwrap();
        // Submissions per key: two in the burst.
        assert!(matches!(refused(c.submit_run(&k, &run_file(3, 0)).await), VpRefusal::SlowDown { .. }));
        // Messages per connection: hello, sign-in, three submissions so far; the sixth passes, the seventh closes.
        assert!(matches!(refused(c.submit_run(&k, &run_file(3, 0)).await), VpRefusal::SlowDown { .. }));
        assert!(matches!(refused(c.submit_run(&k, &run_file(3, 0)).await), VpRefusal::SlowDown { .. }));
        assert!(c.recv().await.is_err(), "closed after the flood");
        // The same key on a new connection still may not submit (the limit is the key's, not the connection's).
        let mut c = open(&h).await;
        c.sign_in(&k, "Ann").await.unwrap();
        assert!(matches!(refused(c.submit_run(&k, &run_file(4, 0)).await), VpRefusal::SlowDown { .. }));
        // Connections per address: four in the burst (two used), then refused.
        let _c3 = open(&h).await;
        let _c4 = open(&h).await;
        assert!(connect(h.local_addr(), Some(h.fingerprint()), None, Duration::from_secs(2)).await.is_err());
    });
    assert_eq!(h.shared().store().runs().unwrap(), 2);
}

#[test]
fn a_client_pinning_another_certificate_does_not_connect_and_a_silent_one_is_dropped() {
    let cfg = VpConfig { sign_in_timeout: Duration::from_millis(500), ..relaxed() };
    let h = start(cfg);
    rt().block_on(async {
        assert!(
            connect(h.local_addr(), Some([0; ob_net::FINGERPRINT_LEN]), None, Duration::from_secs(2)).await.is_err()
        );
        // Says hello, never signs in: closed after the time limit.
        let mut c = open(&h).await;
        let t = std::time::Instant::now();
        assert!(c.recv().await.is_err());
        assert!(t.elapsed() < Duration::from_secs(3));
    });
}

#[test]
fn the_launchers_connection_test_pins_signs_in_and_notices_a_changed_certificate() {
    use ob_net::verified::{Probe, probe};
    let h = start(relaxed());
    let dir = std::env::temp_dir().join(format!("ob-vp-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = KeyStore::new(dir.join("keys"));
    // First contact without a key: the certificate is learned, no key is read or made.
    let Probe::Reached { cert } = probe(h.local_addr(), None, None, WAIT).unwrap() else { panic!("reached") };
    assert_eq!(cert[..16], h.fingerprint()[..], "the pin is the first 16 bytes of that hash");
    assert!(!dir.join("keys").exists());
    // With a key: made on this first use, then the same one.
    assert_eq!(
        probe(h.local_addr(), Some(cert), Some((&store, "Ann")), WAIT).unwrap(),
        Probe::SignedIn { cert, new_player: true }
    );
    assert_eq!(
        probe(h.local_addr(), Some(cert), Some((&store, "Ann")), WAIT).unwrap(),
        Probe::SignedIn { cert, new_player: false }
    );
    assert!(store.existing(&cert).unwrap().is_some());
    // Another certificate at the same address: reported, and no key is made for it.
    let h2 = start(relaxed());
    let Probe::Reached { cert: cert2 } = probe(h2.local_addr(), None, None, WAIT).unwrap() else { panic!("reached") };
    assert_ne!(cert, cert2);
    assert_eq!(
        probe(h2.local_addr(), Some(cert), Some((&store, "Ann")), WAIT).unwrap(),
        Probe::CertChanged { seen: cert2 }
    );
    assert!(store.existing(&cert2).unwrap().is_none());
    // Nobody there: an error in plain words.
    let dead = {
        let s = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        s.local_addr().unwrap()
    };
    let e = probe(dead, None, None, Duration::from_millis(600)).unwrap_err();
    assert!(ob_net::verified::failure_words(&e, dead).contains(&dead.to_string()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A store that is slow for longer than the connections' idle time (a disk that stalls a commit) must not stop the
/// server: the network thread keeps every connection alive, answers a status query and a new connection, and a run
/// submitted meanwhile is stored, and confirmed, once the store goes on.
///
/// The store is held until the test lets go of it, so whatever is answered before that was answered during the stall,
/// however slowly a loaded machine runs this process: no deadline decides the result. A server whose network thread waits
/// for the store fails it all the same: its connections end after the idle time. That time is longer here than the
/// product's (both ends, the stall longer still), as both ends are in this process and one that is not run for a few
/// seconds sends no keep-alive.
#[test]
fn a_store_that_stalls_longer_than_the_idle_time_does_not_stop_the_server() {
    let idle = Duration::from_secs(15);
    assert!(idle > ob_net::IDLE_TIMEOUT);
    // Only a bound on a hung test: a dead connection ends its waits by itself.
    let long = Duration::from_secs(300);
    let h = start(VpConfig { quic_idle: idle, sign_in_timeout: long, idle_timeout: long, ..relaxed() });
    let join = || async { connect_idle(h.local_addr(), Some(h.fingerprint()), None, long, idle).await };
    // A player signed in before the stall, and one that submits during it.
    rt().block_on(async {
        let (ka, kb) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
        let (mut a, mut b) = (join().await.unwrap(), join().await.unwrap());
        // (The sign-ins need the store: done before it stalls.)
        a.sign_in(&ka, "Ann").await.unwrap();
        b.sign_in(&kb, "Bob").await.unwrap();
        let sh = h.shared().clone();
        let (locked_tx, locked_rx) = std::sync::mpsc::channel();
        let (go_tx, go_rx) = std::sync::mpsc::channel::<()>();
        let freed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let staller = {
            let freed = freed.clone();
            std::thread::spawn(move || {
                let store = sh.store();
                locked_tx.send(()).unwrap();
                // Held until the test says the stall has lasted long enough (or the test is gone).
                let _ = go_rx.recv();
                freed.store(true, std::sync::atomic::Ordering::SeqCst);
                drop(store);
            })
        };
        locked_rx.recv().unwrap();
        let run = run_file(1, 100);
        let submit = async {
            let r = b.submit_run(&kb, &run).await.expect("the submit goes through once the store goes on");
            assert!(freed.load(std::sync::atomic::Ordering::SeqCst), "stored before the store was free");
            r
        };
        let meanwhile = async {
            // A status query is answered while the store stalls: "not yet" is an answer.
            let q = a.run_status(&[7; 32]).await;
            assert!(matches!(q, Ok(RunState::Queued)), "status during the stall: {q:?}");
            // A new connection is accepted and greeted.
            let c = join().await.expect("a new connection during the stall");
            c.close().await;
            // The connected player stays connected through more than the idle time.
            tokio::time::sleep(idle + Duration::from_secs(1)).await;
            let q = a.run_status(&[7; 32]).await;
            assert!(matches!(q, Ok(RunState::Queued)), "the connection survived the stall: {q:?}");
            go_tx.send(()).unwrap();
        };
        let (receipt, ()) = tokio::join!(submit, meanwhile);
        assert!(receipt.new);
        assert!(matches!(a.run_status(&[7; 32]).await, Ok(RunState::Unknown)), "answered again once free");
        a.close().await;
        b.close().await;
        staller.join().unwrap();
    });
    assert_eq!(h.shared().store().runs().unwrap(), 1);
}

/// A refusal is delivered on a bad line too: the server closes a connection only after the peer acknowledged the
/// refusal, not after a fixed half second (a lost packet is sent again only after a round trip or two, and the close
/// does not wait for it). The server's link drops everything it sends from 1.5 s to 2.2 s after it started; the
/// refusal is sent inside that, so the old server's close (500 ms later, also dropped) left the player with nothing.
#[test]
fn a_refusal_reaches_a_player_on_a_line_that_drops_it() {
    let mut s = VerifiedServer::new(SocketAddr::new(LO, 0));
    s.config = relaxed();
    s.link = Some(ob_net::LinkProfile::perfect(7).with_outage(1500.0, 700.0));
    let t0 = std::time::Instant::now();
    let h = s.start(RunStore::in_memory(relaxed().store).unwrap()).unwrap();
    rt().block_on(async {
        let mut c = open(&h).await;
        let (me, victim) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
        let sig = Signature::from_bytes(&me.sign(&c.sign_in_message(&victim.public()).unwrap()));
        tokio::time::sleep(Duration::from_millis(1600).saturating_sub(t0.elapsed())).await;
        c.send(&VpUp::SignIn { key: victim.public(), name: "Eve".into(), sig }).await.unwrap();
        assert_eq!(c.recv().await.unwrap(), VpDown::Refused(VpRefusal::BadSignature));
    });
}

/// A test that runs a client and the server in one process on a machine that may not run it for a few seconds (a loaded
/// gate) gives both ends a long QUIC idle time (`VpConfig::quic_idle`, `connect_idle`): the connection lives through the
/// stall. The control, an ordinary connection to the same server, is closed by it, so the stall is what is survived.
#[test]
fn a_patient_connection_lives_through_a_stall_of_its_process() {
    let long = Duration::from_secs(60);
    let h = start(VpConfig { quic_idle: long, ..relaxed() });
    rt().block_on(async {
        let (ka, kb) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
        let mut patient = connect_idle(h.local_addr(), Some(h.fingerprint()), None, long, long).await.expect("connects");
        let mut plain = open(&h).await;
        patient.sign_in(&ka, "Ann").await.unwrap();
        plain.sign_in(&kb, "Bob").await.unwrap();
        // Nothing of this process runs for longer than the ordinary idle time: no keep-alive goes out.
        std::thread::sleep(ob_net::IDLE_TIMEOUT + Duration::from_secs(2));
        let q = patient.run_status(&[7; 32]).await;
        assert!(q.is_ok(), "the patient connection survived the stall: {q:?}");
        assert!(plain.run_status(&[7; 32]).await.is_err(), "an ordinary connection does not (the stall is real)");
        patient.close().await;
    });
}
