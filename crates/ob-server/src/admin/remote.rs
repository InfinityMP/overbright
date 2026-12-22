//! The admin protocol's key way (#1079 L6; docs/developing/admin-protocol.md "Operator keys over the game's port"):
//! remote operators on the server's own UDP port, told apart by the ALPN [`ADMIN_ALPN`], off unless the operator
//! sets `admin-keys = FILE` and `admin-remote = on`.
//!
//! - **Offered only where allowed**: the endpoint's own settings never name the admin ALPN. A connection gets the
//!   settings that do ([`AdminDoor::config_for`], `quinn::Incoming::accept_with`) only when remote admin is on, its
//!   address is in `admin-from` (when set) and the ALPN is not closed server-wide; any other handshake has no admin
//!   ALPN to pick, so a scanner sees the game's ALPNs only.
//! - **Sign-in**: `Hello` → `Welcome` with a fresh 32-byte challenge and no role → `Prove { key, sig }`, checked
//!   against the keys file (role, `until=`) and the sign-in bytes of this connection (the TLS exporter, this server's
//!   certificate hash, the challenge, the key) → `SignedIn { role }`, or `Refused { BadProof }` and the end. Before
//!   the proof only `Hello` and `Prove` are taken, each at most [`limits::PRE_AUTH_FRAME`] bytes, all within
//!   [`limits::AUTH_TIMEOUT_SECS`] of the handshake.
//! - **Lockouts**: [`limits::PROOF_FAILURES`] failed sign-ins from one address (an IPv6 address's /64) lock it out
//!   for [`limits::PROOF_LOCKOUT_SECS`] (`LockedOut`); [`limits::SERVER_PROOF_FAILURES`] a minute server-wide close
//!   the ALPN for [`limits::SERVER_LOCKOUT_SECS`] (logged once, without an address).
//! - **Revocation**: the keys file is read again every quarter second ([`AdminDoor::poll`]); a session whose key left the
//!   file, ran past its `until=` or changed its role is ended with `Refused { BadProof }` and closed.
//! - At most [`limits::REMOTE_SESSIONS`] signed-in sessions at once (`Busy`).

use super::AdminCaller;
use super::keys::{KeyFile, OperatorKey};
use super::live::{AdminEv, EVENT_QUEUE};
use super::stream::{next_up, write_frame};
use ob_net::quinn;
use ob_net_proto::admin::*;
use std::collections::{HashMap, VecDeque};
use std::net::IpAddr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot, watch};

/// An address range of `admin-from` (`192.0.2.0/24`, `2001:db8::/32`, or one address).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    net: IpAddr,
    bits: u8,
}

impl Cidr {
    pub fn parse(s: &str) -> Result<Cidr, String> {
        let bad = || format!("admin-from: '{s}' is not an address or an address range (192.0.2.0/24, 2001:db8::/32)");
        let (a, b) = match s.split_once('/') {
            Some((a, b)) => (a, Some(b)),
            None => (s, None),
        };
        let net: IpAddr = a.parse().map_err(|_| bad())?;
        let max = if net.is_ipv4() { 32 } else { 128 };
        let bits = match b {
            Some(b) => b.parse::<u8>().ok().filter(|n| *n <= max).ok_or_else(bad)?,
            None => max,
        };
        Ok(Cidr { net, bits })
    }

    /// Every range of a setting's value: separated by spaces or commas.
    pub fn parse_list(s: &str) -> Result<Vec<Cidr>, String> {
        s.split(|c: char| c == ',' || c.is_whitespace()).filter(|w| !w.is_empty()).map(Cidr::parse).collect()
    }

    pub fn contains(&self, ip: IpAddr) -> bool {
        let ip = canonical(ip);
        match (canonical(self.net), ip) {
            (IpAddr::V4(n), IpAddr::V4(a)) => {
                let m = if self.bits == 0 { 0 } else { u32::MAX << (32 - u32::from(self.bits.min(32))) };
                u32::from(n) & m == u32::from(a) & m
            }
            (IpAddr::V6(n), IpAddr::V6(a)) => {
                let m = if self.bits == 0 { 0 } else { u128::MAX << (128 - u32::from(self.bits.min(128))) };
                u128::from(n) & m == u128::from(a) & m
            }
            _ => false,
        }
    }
}

impl std::fmt::Display for Cidr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.net, self.bits)
    }
}

/// An IPv4 address mapped into IPv6 (a dual-stack socket's view) as the IPv4 address.
fn canonical(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v) => v.to_ipv4_mapped().map_or(ip, IpAddr::V4),
        v4 => v4,
    }
}

/// What a lockout counts by: an IPv4 address, or an IPv6 address's /64 (one host may hold a whole /64).
fn lock_key(ip: IpAddr) -> IpAddr {
    match canonical(ip) {
        IpAddr::V6(v) => IpAddr::V6((u128::from(v) & (u128::MAX << 64)).into()),
        v4 => v4,
    }
}

/// The settings of the key way (`admin-keys`, `admin-remote = on`, `admin-from`).
#[derive(Debug)]
pub struct RemoteConfig {
    /// The operator keys file, read at the start ([`KeyFile::open`]).
    pub keys: KeyFile,
    /// The addresses allowed to reach the admin ALPN; empty: any.
    pub from: Vec<Cidr>,
}

/// Failed sign-ins and the lockouts they caused.
#[derive(Default)]
struct Lockouts {
    /// Per address (or /64): the failures' times in the last lockout span, and the lockout's end.
    per: HashMap<IpAddr, (VecDeque<Instant>, Option<Instant>)>,
    /// Server-wide failures in the last minute.
    all: VecDeque<Instant>,
    /// The ALPN is closed until then.
    closed_until: Option<Instant>,
}

/// Addresses whose failures are remembered at once; past it the oldest entries without a lockout go first.
const LOCKOUT_ENTRIES: usize = 4096;

impl Lockouts {
    fn locked(&mut self, ip: IpAddr, now: Instant) -> Option<u32> {
        let (_, until) = self.per.get(&lock_key(ip))?;
        let left = until.as_ref()?.checked_duration_since(now).filter(|d| !d.is_zero())?;
        // Whole seconds, rounded up: a lockout with 0.3 s left says 1.
        Some(u32::try_from(left.as_millis().div_ceil(1000)).unwrap_or(u32::MAX))
    }

    fn closed(&self, now: Instant) -> bool {
        self.closed_until.is_some_and(|t| now < t)
    }

    /// `key`: the key the last failure claimed. The log names it, so the owner knows whose line to look at; an address
    /// is never written down.
    fn fail(&mut self, ip: IpAddr, key: Option<&[u8; 32]>, now: Instant) {
        let span = Duration::from_secs(u64::from(limits::PROOF_LOCKOUT_SECS));
        if self.per.len() >= LOCKOUT_ENTRIES {
            self.per.retain(|_, (f, u)| {
                u.is_some_and(|u| now < u) || f.back().is_some_and(|t| now.duration_since(*t) < span)
            });
        }
        let (fails, until) = self.per.entry(lock_key(ip)).or_default();
        while fails.front().is_some_and(|t| now.duration_since(*t) >= span) {
            fails.pop_front();
        }
        fails.push_back(now);
        if fails.len() >= limits::PROOF_FAILURES as usize {
            fails.clear();
            *until = Some(now + span);
            log::warn!(
                "admin: an address is locked out of the key way for {} minutes after {} failed sign-ins (the last {})",
                span.as_secs() / 60,
                limits::PROOF_FAILURES,
                key.map_or("without a key's proof".into(), |k| format!("with key {}", ob_admin::target::key_words(k)))
            );
        }
        while self.all.front().is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60)) {
            self.all.pop_front();
        }
        self.all.push_back(now);
        if self.all.len() >= limits::SERVER_PROOF_FAILURES as usize && !self.closed(now) {
            self.all.clear();
            self.closed_until = Some(now + Duration::from_secs(u64::from(limits::SERVER_LOCKOUT_SECS)));
            log::warn!(
                "admin: {} failed sign-ins in a minute: the key way is closed for {} s",
                limits::SERVER_PROOF_FAILURES,
                limits::SERVER_LOCKOUT_SECS
            );
        }
    }

    fn succeed(&mut self, ip: IpAddr) {
        self.per.remove(&lock_key(ip));
    }

    fn locked_now(&self, now: Instant) -> u32 {
        let n = self.per.values().filter(|(_, u)| u.is_some_and(|u| now < u)).count();
        u32::try_from(n).unwrap_or(u32::MAX)
    }
}

/// One signed-in remote session as the door keeps it.
struct Open {
    key: [u8; 32],
    role: Role,
    close: watch::Sender<bool>,
}

struct Inner {
    keys: Mutex<KeyFile>,
    last_used: Mutex<HashMap<[u8; 32], u64>>,
    locks: Mutex<Lockouts>,
    sessions: Mutex<HashMap<u64, Open>>,
    signed_in: AtomicUsize,
    next_sid: AtomicU64,
    cert_hash: [u8; 32],
    from: Vec<Cidr>,
    with_admin: Arc<quinn::ServerConfig>,
}

/// The key way of one server: its keys, lockouts and open sessions. Cheap to clone (shared).
#[derive(Clone)]
pub struct AdminDoor {
    inner: Arc<Inner>,
}

/// Remote sessions' ids start here, far from the local socket's (1, 2, …), as both meet in the hub's loop.
const FIRST_REMOTE_SID: u64 = 1 << 48;

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl AdminDoor {
    /// The door of a server with this identity (`verified`: it answers verified play on the same socket too, #991).
    pub fn new(
        cfg: RemoteConfig,
        identity: &ob_net::ServerIdentity,
        verified: bool,
    ) -> Result<AdminDoor, ob_net::NetError> {
        let with_admin = ob_net::game_server_config(identity, verified, true)?;
        Ok(AdminDoor {
            inner: Arc::new(Inner {
                keys: Mutex::new(cfg.keys),
                last_used: Mutex::default(),
                locks: Mutex::default(),
                sessions: Mutex::default(),
                signed_in: AtomicUsize::new(0),
                next_sid: AtomicU64::new(FIRST_REMOTE_SID),
                cert_hash: identity.cert_hash(),
                from: cfg.from,
                with_admin,
            }),
        })
    }

    /// The settings a connection from `ip` is accepted with: those that offer the admin ALPN when this address may
    /// reach it now, else None (the endpoint's own, which never name it).
    pub fn config_for(&self, ip: IpAddr) -> Option<Arc<quinn::ServerConfig>> {
        let i = &self.inner;
        if !i.from.is_empty() && !i.from.iter().any(|c| c.contains(ip)) {
            return None;
        }
        if lock(&i.locks).closed(Instant::now()) {
            return None;
        }
        Some(i.with_admin.clone())
    }

    /// Whether the keys file's last read failed (the health warning).
    pub fn keys_failing(&self) -> bool {
        lock(&self.inner.keys).failing
    }

    /// Addresses locked out now (the health number).
    pub fn lockouts_now(&self) -> u32 {
        lock(&self.inner.locks).locked_now(Instant::now())
    }

    /// The key way's health numbers: the addresses locked out now, and a keys file that does not read.
    pub fn fill_health(&self, h: &mut Health) {
        h.lockouts_now = self.lockouts_now();
        if self.keys_failing() {
            h.warnings.push(HealthWarning::AdminKeysUnreadable);
            h.warnings.sort_by_key(|w| *w as u8);
            h.warnings.dedup();
        }
    }

    /// The keys in force, for the owner's `Keys`.
    pub fn key_rows(&self) -> Vec<KeyRow> {
        let used = lock(&self.inner.last_used).clone();
        let now = unix_ms();
        lock(&self.inner.keys)
            .keys
            .iter()
            .filter(|k| k.in_force(now))
            .take(limits::MAX_KEYS)
            .map(|k| KeyRow {
                key: k.key,
                role: k.role,
                until_day: k.until_day,
                note: k.note.clone(),
                last_used_ms: used.get(&k.key).copied(),
            })
            .collect()
    }

    /// Signed-in remote sessions now.
    pub fn sessions(&self) -> usize {
        self.inner.signed_in.load(Ordering::SeqCst)
    }

    /// Reads the keys file again (every quarter second, from the server's tick) and ends every session whose key is no
    /// longer in force with the role it signed in with (removed, past its `until=`, another role). Returns the keys
    /// the file gained and lost (with their notes) when it changed, for the audit log.
    pub fn poll(&self) -> Option<(Vec<OperatorKey>, Vec<OperatorKey>)> {
        let now = unix_ms();
        let (change, keys) = {
            let mut k = lock(&self.inner.keys);
            let old = k.poll();
            let change = old.map(|old| {
                let added: Vec<OperatorKey> =
                    k.keys.iter().filter(|n| !old.iter().any(|o| o.key == n.key)).cloned().collect();
                let removed: Vec<OperatorKey> =
                    old.into_iter().filter(|o| !k.keys.iter().any(|n| n.key == o.key)).collect();
                (added, removed)
            });
            (change, k.keys.clone())
        };
        for (sid, s) in lock(&self.inner.sessions).iter() {
            let holds = keys.iter().any(|k| k.key == s.key && k.role == s.role && k.in_force(now));
            if !holds && !*s.close.borrow() {
                log::info!("admin: remote session {sid} closed: its operator key is no longer in force");
                let _ = s.close.send(true);
            }
        }
        change.filter(|(a, r)| !a.is_empty() || !r.is_empty())
    }

    /// Records a failed sign-in from `ip`.
    fn fail(&self, ip: IpAddr, key: Option<&[u8; 32]>) {
        lock(&self.inner.locks).fail(ip, key, Instant::now());
    }

    /// One connection whose handshake chose the admin ALPN, from its handshake to its end. `hub`: the server loop's
    /// admin channel.
    pub async fn serve(&self, conn: quinn::Connection, ip: IpAddr, hub: mpsc::Sender<AdminEv>) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(u64::from(limits::AUTH_TIMEOUT_SECS));
        let refuse = |why| AdminDown::Refused { id: None, why };
        let Ok(export) = ob_net::admin_remote::export_admin(&conn) else {
            conn.close(1u32.into(), b"no session key");
            return;
        };
        let (mut send, mut recv) = match tokio::time::timeout_at(deadline, conn.accept_bi()).await {
            Ok(Ok(s)) => s,
            _ => {
                self.fail(ip, None);
                conn.close(1u32.into(), b"no admin stream");
                return;
            }
        };
        let mut frames = frame_reader(limits::PRE_AUTH_FRAME);
        let mut buf = vec![0u8; 1024];
        let hello =
            tokio::time::timeout_at(deadline, next_up(&mut recv, &mut frames, &mut buf, limits::PRE_AUTH_FRAME)).await;
        match hello {
            Ok(Some(AdminUp::Hello { version, .. })) if version != ADMIN_VERSION => {
                // Another version is not a failed sign-in: it gets the words that say which side to update.
                let _ = write_frame(&mut send, &refuse(AdminRefusal::Version { server: ADMIN_VERSION })).await;
                return end(conn, send).await;
            }
            Ok(Some(AdminUp::Hello { .. })) => {}
            _ => {
                // A late hello, another message first, an oversized or broken frame: closed, and counted.
                self.fail(ip, None);
                conn.close(2u32.into(), b"protocol");
                return;
            }
        }
        let locked = lock(&self.inner.locks).locked(ip, Instant::now());
        if let Some(secs) = locked {
            let _ = write_frame(&mut send, &refuse(AdminRefusal::LockedOut { secs })).await;
            return end(conn, send).await;
        }
        if self.inner.signed_in.load(Ordering::SeqCst) >= limits::REMOTE_SESSIONS {
            let _ = write_frame(&mut send, &refuse(AdminRefusal::Busy)).await;
            return end(conn, send).await;
        }
        let mut challenge = [0u8; 32];
        if getrandom::fill(&mut challenge).is_err() {
            conn.close(1u32.into(), b"no randomness");
            return;
        }
        let (tx, rx) = oneshot::channel();
        if hub.send(AdminEv::Info { reply: tx }).await.is_err() {
            return;
        }
        let Ok(mut welcome) = rx.await else { return };
        if let AdminDown::Welcome { role, challenge: c, .. } = &mut welcome {
            *role = None;
            *c = Some(challenge);
        }
        if !write_frame(&mut send, &welcome).await {
            return;
        }
        let prove =
            tokio::time::timeout_at(deadline, next_up(&mut recv, &mut frames, &mut buf, limits::PRE_AUTH_FRAME)).await;
        let Ok(Some(AdminUp::Prove { key, sig })) = prove else {
            self.fail(ip, None);
            conn.close(2u32.into(), b"protocol");
            return;
        };
        let now = unix_ms();
        let line = lock(&self.inner.keys).find(&key, now).cloned();
        let proven = ob_net::admin_remote::check_proof(&export, &self.inner.cert_hash, &challenge, &key, &sig);
        let Some(line) = line.filter(|_| proven) else {
            self.fail(ip, Some(&key));
            let note =
                lock(&self.inner.keys).keys.iter().find(|k| k.key == key).map(|k| k.note.clone()).unwrap_or_default();
            let _ = hub.send(AdminEv::AuthFailed { key, note }).await;
            let _ = write_frame(&mut send, &refuse(AdminRefusal::BadProof)).await;
            return end(conn, send).await;
        };
        lock(&self.inner.locks).succeed(ip);
        if self.inner.signed_in.fetch_add(1, Ordering::SeqCst) >= limits::REMOTE_SESSIONS {
            self.inner.signed_in.fetch_sub(1, Ordering::SeqCst);
            let _ = write_frame(&mut send, &refuse(AdminRefusal::Busy)).await;
            return end(conn, send).await;
        }
        let sid = self.inner.next_sid.fetch_add(1, Ordering::Relaxed);
        let (close_tx, close_rx) = watch::channel(false);
        lock(&self.inner.sessions).insert(sid, Open { key, role: line.role, close: close_tx });
        lock(&self.inner.last_used).insert(key, now);
        let caller = AdminCaller { role: line.role, actor: Actor::Key { key, note: line.note.clone() } };
        let (ev_tx, ev_rx) = mpsc::channel::<AdminEvent>(EVENT_QUEUE);
        let (tx, rx) = oneshot::channel();
        let opened =
            hub.send(AdminEv::Open { sid, caller, events: ev_tx, reply: tx }).await.is_ok() && rx.await.is_ok();
        if opened && write_frame(&mut send, &AdminDown::SignedIn { role: line.role }).await {
            frames.set_cap(limits::MAX_FRAME);
            super::stream::run(recv, send, frames, sid, hub, ev_rx, Some(close_rx)).await;
            // What the writer handed over gets a moment to arrive before the connection closes.
            let _ = tokio::time::timeout(Duration::from_millis(500), conn.closed()).await;
        } else if opened {
            let _ = hub.send(AdminEv::Close { sid, reads: 0 }).await;
        }
        lock(&self.inner.sessions).remove(&sid);
        self.inner.signed_in.fetch_sub(1, Ordering::SeqCst);
        conn.close(0u32.into(), b"bye");
    }
}

/// Ends a session after a refusal: the stream finished, a moment for it to arrive, then the connection closed.
async fn end(conn: quinn::Connection, mut send: quinn::SendStream) {
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_millis(500), conn.closed()).await;
    conn.close(0u32.into(), b"refused");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_match_their_addresses() {
        let c = Cidr::parse("192.0.2.0/24").unwrap();
        assert!(c.contains("192.0.2.77".parse().unwrap()));
        assert!(c.contains("::ffff:192.0.2.1".parse().unwrap()));
        assert!(!c.contains("192.0.3.1".parse().unwrap()));
        assert!(!c.contains("2001:db8::1".parse().unwrap()));
        let one = Cidr::parse("2001:db8::5").unwrap();
        assert!(one.contains("2001:db8::5".parse().unwrap()));
        assert!(!one.contains("2001:db8::6".parse().unwrap()));
        assert!(Cidr::parse("0.0.0.0/0").unwrap().contains("8.8.8.8".parse().unwrap()));
        assert_eq!(Cidr::parse_list("10.0.0.0/8, 2001:db8::/32").unwrap().len(), 2);
        for bad in ["10.0.0.0/33", "host", "10.0.0/8", "::/129"] {
            assert!(Cidr::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn three_failures_lock_an_address_and_twenty_close_the_way() {
        let mut l = Lockouts::default();
        let t = Instant::now();
        let a: IpAddr = "198.51.100.7".parse().unwrap();
        l.fail(a, None, t);
        l.fail(a, None, t);
        assert_eq!(l.locked(a, t), None);
        l.fail(a, None, t);
        assert_eq!(l.locked(a, t), Some(limits::PROOF_LOCKOUT_SECS));
        assert_eq!(l.locked(a, t + Duration::from_secs(u64::from(limits::PROOF_LOCKOUT_SECS))), None);
        // One host's IPv6 /64 is one address here.
        let (v1, v2): (IpAddr, IpAddr) = ("2001:db8:1:2::1".parse().unwrap(), "2001:db8:1:2:ffff::9".parse().unwrap());
        l.fail(v1, None, t);
        l.fail(v2, None, t);
        l.fail(v1, None, t);
        assert!(l.locked(v2, t).is_some());
        assert!(l.locked("2001:db8:1:3::1".parse().unwrap(), t).is_none());
        assert!(!l.closed(t));
        for i in 0..14u8 {
            l.fail(IpAddr::from([203, 0, 113, i]), None, t);
        }
        assert!(l.closed(t), "20 failures a minute close the key way");
        assert!(!l.closed(t + Duration::from_secs(u64::from(limits::SERVER_LOCKOUT_SECS))));
        // A success clears the address's count.
        let b: IpAddr = "198.51.100.8".parse().unwrap();
        l.fail(b, None, t);
        l.fail(b, None, t);
        l.succeed(b);
        l.fail(b, None, t);
        assert_eq!(l.locked(b, t), None);
    }
}
