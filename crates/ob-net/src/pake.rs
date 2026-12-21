//! The room code's proof: a password-authenticated key exchange (SPAKE2) between the joiner and the host.
//!
//! A room code has two parts ([`RoomCode`]): the room part ([`RoomId`], 20 bits), which only says which host to look
//! for and is all a meeting server (rendezvous) or a relay ever sees, and the secret ([`Secret`], 30 bits), which never
//! leaves the two games. A direct short code carries the host's address instead of the room part, with the same
//! secret.
//!
//! The connection's TLS certificate is not checked by name or pin; it is accepted provisionally, and nothing from the
//! host is trusted until both ends have proven they know the secret, over the connection itself, without sending it.
//! Both confirmations cover the TLS session's exported key and the host certificate's hash, so the proof belongs to
//! this one connection: a man in the middle has two different TLS sessions and cannot pass one end's messages to the
//! other, and without the secret cannot make up its own. Each try tests one guess of the secret and nothing else
//! (SPAKE2 gives an eavesdropper and a failed try nothing to test other guesses against offline). The host counts
//! every try ([`AttemptGuard`]); after [`MAX_FAILURES`] wrong ones the code is renewed, so a guess succeeds with at
//! most 5 in 2^30 per code. The reasoning in plain words is in docs/playing/online.md.
//!
//! On the first stream of the connection (the control stream is the second):
//!   joiner -> host   version (u16 LE), A (33 bytes: the SPAKE2 message)
//!   host   -> joiner 0, B (33 bytes), confirm_host (32 bytes)     the exchange goes on
//!                    1, version (u16 LE)                          the host speaks another protocol version
//!                    2                                            no try from this address now (it is out of tries)
//!                    3                                            no try now (the code's tries are all under way)
//!   joiner -> host   confirm_joiner (32 bytes)                    only when confirm_host was right
//!   host   -> joiner 1                                            accepted
//! A confirm is SHA-256 over a label, the role, the shared key, the exported session key, the certificate's hash, the
//! version and both messages. The host handles no join, sends no room state and relays no position before it has
//! checked confirm_joiner (the server reads the control stream only after [`authenticate_host`] returned Ok).

use crate::NetError;
use ob_net_proto::PROTOCOL_VERSION;
use rand_core::{OsRng, RngCore};
use sha2::{Digest, Sha256};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The ALPN name of a connection that authenticates with the secret (the pinned-certificate one is
/// `ob_net_proto::ALPN`). `/2`: the exchange starts with the protocol version and covers the certificate.
pub const PAKE_ALPN: &[u8] = b"overbright-pake/2";

/// Bits of the secret in a code (about a billion values; 6 characters).
pub const SECRET_BITS: u32 = 30;
/// Bits of the room part of a room code (about a million values; 4 characters).
pub const ROOM_BITS: u32 = 20;

const EXPORT_LABEL: &[u8] = b"EXPORTER-overbright-join-code";
const MSG_LEN: usize = 33;

/// Wrong tries a code takes in all, from every address together, before the host renews it.
pub const MAX_FAILURES: u32 = 5;

/// The code's secret: [`SECRET_BITS`] bits.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Secret(u32);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(..)")
    }
}

impl Secret {
    const MASK: u32 = (1 << SECRET_BITS) - 1;

    /// A new random secret.
    pub fn generate() -> Self {
        Secret(OsRng.next_u32() & Self::MASK)
    }

    /// From its bits (the upper bits are dropped).
    pub fn from_bits(v: u32) -> Self {
        Secret(v & Self::MASK)
    }

    pub fn bits(self) -> u32 {
        self.0
    }

    fn password(self) -> Password {
        let mut p = b"overbright join code".to_vec();
        p.extend_from_slice(&self.0.to_be_bytes());
        Password::new(p)
    }
}

/// The room part of a room code: which host to look for. Not secret: the local network's discovery and, later, a
/// meeting server see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct RoomId(u32);

impl RoomId {
    const MASK: u32 = (1 << ROOM_BITS) - 1;

    pub fn generate() -> Self {
        RoomId(OsRng.next_u32() & Self::MASK)
    }

    /// From its bits (the upper bits are dropped).
    pub fn from_bits(v: u32) -> Self {
        RoomId(v & Self::MASK)
    }

    pub fn bits(self) -> u32 {
        self.0
    }
}

/// A hosted game's code: the room part and the secret. Its text is [`RoomCode::to_text`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoomCode {
    pub room: RoomId,
    pub secret: Secret,
}

impl RoomCode {
    /// A new random code.
    pub fn generate() -> Self {
        RoomCode { room: RoomId::generate(), secret: Secret::generate() }
    }

    /// Where the code of the server whose identity is kept in `identity` is kept: beside it, `.secret` added.
    pub fn file_beside(identity: &std::path::Path) -> std::path::PathBuf {
        let mut f = identity.as_os_str().to_owned();
        f.push(".secret");
        f.into()
    }

    /// The file's code and whether it was marked used. A file of 0.10.1 (the secret alone) gets a new room part.
    fn read(path: &std::path::Path) -> Result<Option<(Self, bool)>, NetError> {
        let t = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let bad = || NetError::Tls(format!("{}: not a join-code secret", path.display()));
        let mut words = t.split_whitespace();
        let secret = words.next().and_then(|n| n.parse::<u32>().ok()).filter(|v| *v <= Secret::MASK).ok_or_else(bad)?;
        let (mut room, mut used) = (None, false);
        for w in words {
            match w {
                "used" => used = true,
                n => room = Some(n.parse::<u32>().ok().filter(|v| *v <= RoomId::MASK).ok_or_else(bad)?),
            }
        }
        let code = RoomCode { room: room.map(RoomId).unwrap_or_else(RoomId::generate), secret: Secret(secret) };
        if room.is_none() {
            code.write(path, used)?;
        }
        Ok(Some((code, used)))
    }

    /// The code kept in `path`, or a new one written there (readable by its owner only on Unix). A host that keeps
    /// the file keeps its code.
    pub fn load_or_create(path: &std::path::Path) -> Result<Self, NetError> {
        match Self::read(path)? {
            Some((c, _)) => Ok(c),
            None => {
                let c = Self::generate();
                c.save(path)?;
                Ok(c)
            }
        }
    }

    /// The code for a hosted game about to be shown or started: the one in `path` unless that was marked used by a
    /// session that has run ([`RoomCode::mark_used`]), else a new one (written). A host that never runs a session
    /// twice with the same code is what a launcher wants; a server that keeps its file ([`RoomCode::load_or_create`])
    /// keeps its code.
    pub fn for_next_session(path: &std::path::Path) -> Result<Self, NetError> {
        match Self::read(path)? {
            Some((_, true)) => {
                let c = Self::generate();
                c.save(path)?;
                Ok(c)
            }
            Some((c, false)) => Ok(c),
            None => Self::load_or_create(path),
        }
    }

    /// Marks the code in `path` as used by a session: [`RoomCode::for_next_session`] then makes a new one.
    pub fn mark_used(path: &std::path::Path) -> Result<(), NetError> {
        Self::load_or_create(path)?.write(path, true)
    }

    /// Writes the code to `path` (replacing it), readable by its owner only on Unix.
    pub fn save(self, path: &std::path::Path) -> Result<(), NetError> {
        self.write(path, false)
    }

    fn write(self, path: &std::path::Path, used: bool) -> Result<(), NetError> {
        use std::io::Write;
        let mut o = std::fs::OpenOptions::new();
        o.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            o.mode(0o600);
        }
        let used = if used { " used" } else { "" };
        o.open(path)?.write_all(format!("{} {}{used}\n", self.secret.0, self.room.0).as_bytes())?;
        Ok(())
    }
}

/// Why a host did not take a joiner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthFailure {
    /// The joiner did not know the secret (or the connection was tampered with).
    WrongSecret,
    /// This address has used up its tries for a while.
    Locked,
    /// The code's tries are all under way at once (a burst of joiners); none is started.
    Busy,
    /// The joiner speaks another protocol version (no try was counted).
    Version(u16),
    /// The joiner did not follow the exchange (no try was counted unless it got the host's answer).
    Protocol,
}

/// The limits on tries that a host may set (the per-code limit, [`MAX_FAILURES`], is fixed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Wrong tries one address may make before it gets no more for [`Limits::address_memory`].
    pub failures_per_address: u32,
    pub address_memory: Duration,
    /// Handshakes (new connections of any kind) one address may start at once, and how many more per minute after
    /// that. Checked before the exchange starts.
    pub handshake_burst: u32,
    pub handshakes_per_minute: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            failures_per_address: 3,
            address_memory: Duration::from_secs(600),
            handshake_burst: 8,
            handshakes_per_minute: 12,
        }
    }
}

/// What a host's code went through, for the host's screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodeStatus {
    /// The code joiners need now.
    pub code: RoomCode,
    /// How often it was renewed because of wrong tries.
    pub renewals: u32,
    /// Wrong tries since the host started, on every code.
    pub failed_tries: u32,
}

/// Keeps the host's code and counts the tries on it. Every try counts as wrong when it starts and is given back when
/// it succeeds, so a try that is dropped half way (a guesser who saw the host's confirmation did not match and hung up)
/// counts as wrong. After [`MAX_FAILURES`] wrong tries, from all addresses together, the code is renewed: a new room
/// part and a new secret. The players already in are not touched; their connections were proven with the old one.
#[derive(Debug)]
pub struct AttemptGuard {
    inner: Mutex<GuardState>,
    limits: Limits,
}

#[derive(Debug)]
struct GuardState {
    code: RoomCode,
    /// Bumped by each renewal: a try counts against the code it started on.
    generation: u64,
    failures: u32,
    pending: u32,
    renewals: u32,
    failed_total: u32,
    by_address: HashMap<IpAddr, (u32, Instant)>,
    /// Handshake tokens per address and when they were last topped up.
    handshakes: HashMap<IpAddr, (f64, Instant)>,
}

/// One counted try. Dropped without [`Try::succeeded`], it is a wrong one.
#[derive(Debug)]
pub struct Try<'a> {
    guard: &'a AttemptGuard,
    ip: IpAddr,
    generation: u64,
    secret: Secret,
    done: bool,
}

impl AttemptGuard {
    pub fn new(code: RoomCode) -> Self {
        Self::with_limits(code, Limits::default())
    }

    pub fn with_limits(code: RoomCode, limits: Limits) -> Self {
        AttemptGuard {
            inner: Mutex::new(GuardState {
                code,
                generation: 0,
                failures: 0,
                pending: 0,
                renewals: 0,
                failed_total: 0,
                by_address: HashMap::new(),
                handshakes: HashMap::new(),
            }),
            limits,
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, GuardState> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The code joiners need now.
    pub fn code(&self) -> RoomCode {
        self.state().code
    }

    /// Takes the room part a meeting server granted (it keeps room parts apart); the secret stays. Only the room part
    /// changes, so the tries counted so far stay counted.
    pub fn adopt_room(&self, room: RoomId) {
        self.state().code.room = room;
    }

    pub fn status(&self) -> CodeStatus {
        let g = self.state();
        CodeStatus { code: g.code, renewals: g.renewals, failed_tries: g.failed_total }
    }

    /// Gives back the handshake [`Self::allow_handshake`] took from `ip` (up to the burst), for a connection that turned
    /// out to be another service's and was charged to that service's own limit (verified play on a lobby server's
    /// socket, #991). Only after that service admitted it: the address's handshakes stay held to the two limits.
    pub fn refund_handshake(&self, ip: IpAddr) {
        let burst = self.limits.handshake_burst as f64;
        if let Some(e) = self.state().handshakes.get_mut(&ip) {
            e.0 = (e.0 + 1.0).min(burst);
        }
    }

    /// Whether `ip` may start another handshake now (a token bucket per address). Called before anything else is
    /// done for a new connection.
    pub fn allow_handshake(&self, ip: IpAddr) -> bool {
        let now = Instant::now();
        let (burst, per_s) = (self.limits.handshake_burst as f64, self.limits.handshakes_per_minute as f64 / 60.0);
        let mut g = self.state();
        if g.handshakes.len() > 4096 {
            g.handshakes.retain(|_, (tokens, t)| *tokens + now.duration_since(*t).as_secs_f64() * per_s < burst);
        }
        let e = g.handshakes.entry(ip).or_insert((burst, now));
        e.0 = (e.0 + now.duration_since(e.1).as_secs_f64() * per_s).min(burst);
        e.1 = now;
        if e.0 >= 1.0 {
            e.0 -= 1.0;
            true
        } else {
            false
        }
    }

    /// How long `ip` has to wait before it may try again (`None`: it may try now). The wait runs from its last wrong
    /// try, so a guesser that keeps knocking does not shorten it.
    pub fn locked_for(&self, ip: IpAddr) -> Option<Duration> {
        let g = self.state();
        let (n, last) = *g.by_address.get(&ip)?;
        if n < self.limits.failures_per_address {
            return None;
        }
        self.limits.address_memory.checked_sub(Instant::now().duration_since(last)).filter(|d| !d.is_zero())
    }

    /// Starts a try from `ip` on the current code; Err when the address has used up its tries, or when the code's
    /// remaining tries are all under way.
    pub fn begin(&self, ip: IpAddr) -> Result<Try<'_>, AuthFailure> {
        let mut g = self.state();
        let now = Instant::now();
        let memory = self.limits.address_memory;
        g.by_address.retain(|_, (_, t)| now.duration_since(*t) < memory);
        if g.by_address.get(&ip).is_some_and(|e| e.0 >= self.limits.failures_per_address) {
            return Err(AuthFailure::Locked);
        }
        // At most MAX_FAILURES tries ever run against one code: the wrong ones so far and those under way.
        if g.failures + g.pending >= MAX_FAILURES {
            return Err(AuthFailure::Busy);
        }
        let e = g.by_address.entry(ip).or_insert((0, now));
        e.0 += 1;
        e.1 = now;
        g.pending += 1;
        Ok(Try { guard: self, ip, generation: g.generation, secret: g.code.secret, done: false })
    }
}

impl Try<'_> {
    /// The secret of the code this try runs against.
    pub fn secret(&self) -> Secret {
        self.secret
    }

    /// The try was the right secret: it does not count.
    pub fn succeeded(mut self) {
        self.done = true;
        let mut g = self.guard.state();
        if g.generation == self.generation {
            g.pending = g.pending.saturating_sub(1);
        }
        if let Some(e) = g.by_address.get_mut(&self.ip) {
            e.0 = e.0.saturating_sub(1);
        }
    }
}

impl Drop for Try<'_> {
    fn drop(&mut self) {
        if self.done {
            return;
        }
        let mut g = self.guard.state();
        g.failed_total = g.failed_total.saturating_add(1);
        if g.generation != self.generation {
            return;
        }
        g.pending = g.pending.saturating_sub(1);
        g.failures += 1;
        if g.failures >= MAX_FAILURES {
            g.code = RoomCode::generate();
            g.generation += 1;
            g.failures = 0;
            g.pending = 0;
            g.renewals += 1;
            log::warn!("online: the room code was renewed after {MAX_FAILURES} wrong tries");
        }
    }
}

fn identities(export: &[u8; 32]) -> (Identity, Identity) {
    let mk = |label: &[u8]| {
        let mut v = label.to_vec();
        v.extend_from_slice(export);
        Identity::new(&v)
    };
    (mk(b"overbright joiner"), mk(b"overbright host"))
}

/// What both confirmations are computed over besides the role: everything that makes this exchange this connection's.
struct Transcript<'a> {
    key: &'a [u8],
    export: &'a [u8; 32],
    cert: &'a [u8; 32],
    version: u16,
    a: &'a [u8],
    b: &'a [u8],
}

impl Transcript<'_> {
    fn confirm(&self, role: &[u8]) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(b"overbright join confirm 2");
        h.update(role);
        h.update(self.key);
        h.update(self.export);
        h.update(self.cert);
        h.update(self.version.to_le_bytes());
        h.update(self.a);
        h.update(self.b);
        h.finalize().into()
    }
}

fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

fn export_key(conn: &quinn::Connection) -> Result<[u8; 32], NetError> {
    let mut out = [0u8; 32];
    conn.export_keying_material(&mut out, EXPORT_LABEL, b"").map_err(|_| NetError::Tls("no session key".into()))?;
    Ok(out)
}

/// The host certificate a joiner's connection got (the first of the chain), as DER.
pub(crate) fn peer_cert(conn: &quinn::Connection) -> Option<Vec<u8>> {
    let certs = conn.peer_identity()?.downcast::<Vec<rustls::pki_types::CertificateDer<'static>>>().ok()?;
    certs.first().map(|c| c.as_ref().to_vec())
}

/// The fingerprint of the certificate the host of `conn` showed: what a joiner pins once the secret proved the host
/// (a reconnect with the resume token then needs that certificate, as a long code does).
pub fn peer_fingerprint(conn: &quinn::Connection) -> Option<[u8; crate::FINGERPRINT_LEN]> {
    peer_cert(conn).map(|c| crate::tls::fingerprint_of(&c))
}

async fn read_exact(recv: &mut quinn::RecvStream, n: usize, wait: Duration) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n];
    tokio::time::timeout(wait, recv.read_exact(&mut b)).await.ok()?.ok()?;
    Some(b)
}

/// The words for a wrong secret; the launcher and the game show them.
pub const WRONG_CODE: &str =
    "the code is wrong (check it with the host; it changes when someone tried too many wrong codes)";

/// The joiner's side: proves the secret to the host on a first stream of `conn`. Ok with the fingerprint of the host's
/// certificate, now proven; Err with the words when the host did not accept it (a wrong secret, a host that is not the
/// one the code names, another version, a host that is not taking tries).
pub(crate) async fn authenticate_joiner(
    conn: &quinn::Connection,
    secret: Secret,
    wait: Duration,
) -> Result<[u8; crate::FINGERPRINT_LEN], NetError> {
    authenticate_joiner_as(conn, secret, PROTOCOL_VERSION, wait).await
}

async fn authenticate_joiner_as(
    conn: &quinn::Connection,
    secret: Secret,
    version: u16,
    wait: Duration,
) -> Result<[u8; crate::FINGERPRINT_LEN], NetError> {
    let fail = |m: &str| NetError::Connect(m.to_string());
    let export = export_key(conn)?;
    let cert_der = peer_cert(conn).ok_or_else(|| NetError::Tls("the host showed no certificate".into()))?;
    let cert = crate::tls::cert_hash(&cert_der);
    let (ida, idb) = identities(&export);
    let (state, a) = Spake2::<Ed25519Group>::start_a(&secret.password(), &ida, &idb);
    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| fail(&e.to_string()))?;
    let mut opening = version.to_le_bytes().to_vec();
    opening.extend_from_slice(&a);
    send.write_all(&opening).await.map_err(|e| fail(&e.to_string()))?;
    let no_answer = || fail("the host did not answer the code (is it the right code, and is the host still running?)");
    let status = read_exact(&mut recv, 1, wait).await.ok_or_else(no_answer)?;
    match status[0] {
        0 => {}
        1 => {
            let v = read_exact(&mut recv, 2, wait).await.ok_or_else(no_answer)?;
            let theirs = u16::from_le_bytes([v[0], v[1]]);
            return Err(fail(&version_refusal(theirs, version)));
        }
        2 => {
            let wait = read_exact(&mut recv, 2, wait).await.map(|b| u16::from_le_bytes([b[0], b[1]]));
            return Err(fail(&locked_words(wait)));
        }
        3 => return Err(fail("the host is busy with other joiners: try again in a moment")),
        _ => return Err(no_answer()),
    }
    let reply = read_exact(&mut recv, MSG_LEN + 32, wait).await.ok_or_else(no_answer)?;
    let (b, theirs) = reply.split_at(MSG_LEN);
    let key = state.finish(b).map_err(|_| fail("the host's answer was not valid"))?;
    let t = Transcript { key: &key, export: &export, cert: &cert, version, a: &a, b };
    if !same(&t.confirm(b"host"), theirs) {
        // A wrong secret, or a host that is not the one the code names (it cannot know the secret), or a man in the
        // middle (its TLS session differs from the host's). The joiner sends nothing more.
        return Err(fail(WRONG_CODE));
    }
    send.write_all(&t.confirm(b"joiner")).await.map_err(|e| fail(&e.to_string()))?;
    match read_exact(&mut recv, 1, wait).await {
        Some(v) if v == [1] => {
            let _ = send.finish();
            Ok(crate::tls::fingerprint_of(&cert_der))
        }
        _ => Err(fail("the host did not accept the code")),
    }
}

/// The words for a host that speaks protocol `theirs` to a joiner speaking `ours`: which side is older.
fn version_refusal(theirs: u16, ours: u16) -> String {
    if ours == PROTOCOL_VERSION {
        ob_net_proto::version_words("the host", theirs)
    } else {
        // A test speaking another version than this build's.
        format!("the host runs another Overbright version (online protocol {theirs}, this game {ours}): both need the same version")
    }
}

/// The words for a joiner the host locked out after wrong codes, with the wait when the host said it.
pub fn locked_words(wait_s: Option<u16>) -> String {
    let wait = match wait_s {
        Some(s) if s > 90 => format!("try again in {} minutes", u32::from(s).div_ceil(60)),
        Some(s) => format!("try again in {s} seconds"),
        None => "wait a few minutes".to_string(),
    };
    format!("the host is not taking tries from here right now (too many wrong codes): {wait} and ask the host for the current code")
}

/// The host's side: waits for the joiner's proof on the first stream of `conn`. A try is counted when the joiner's
/// first message arrives (after its version was checked). Ok when the joiner knew the current code's secret. `cert` is
/// the hash of the host's own certificate ([`crate::ServerIdentity::cert_hash`]).
pub async fn authenticate_host(
    conn: &quinn::Connection,
    guard: &AttemptGuard,
    cert: &[u8; 32],
    wait: Duration,
) -> Result<(), AuthFailure> {
    let (mut send, mut recv) = tokio::time::timeout(wait, conn.accept_bi())
        .await
        .map_err(|_| AuthFailure::Protocol)?
        .map_err(|_| AuthFailure::Protocol)?;
    let v = read_exact(&mut recv, 2, wait).await.ok_or(AuthFailure::Protocol)?;
    let version = u16::from_le_bytes([v[0], v[1]]);
    if version != PROTOCOL_VERSION {
        let mut out = vec![1u8];
        out.extend_from_slice(&PROTOCOL_VERSION.to_le_bytes());
        let _ = send.write_all(&out).await;
        let _ = send.finish();
        let _ = tokio::time::timeout(Duration::from_millis(500), send.stopped()).await;
        return Err(AuthFailure::Version(version));
    }
    let a = read_exact(&mut recv, MSG_LEN, wait).await.ok_or(AuthFailure::Protocol)?;
    let attempt = match guard.begin(conn.remote_address().ip()) {
        Ok(t) => t,
        Err(why) => {
            // Locked: the status, then the seconds to wait (u16 little-endian), so the joiner's dialog can say how long.
            let reply = match why {
                AuthFailure::Busy => vec![3],
                _ => {
                    let wait = guard.locked_for(conn.remote_address().ip()).unwrap_or_default();
                    let secs = u16::try_from(wait.as_secs().saturating_add(1)).unwrap_or(u16::MAX);
                    let mut r = vec![2];
                    r.extend_from_slice(&secs.to_le_bytes());
                    r
                }
            };
            let _ = send.write_all(&reply).await;
            let _ = send.finish();
            let _ = tokio::time::timeout(Duration::from_millis(500), send.stopped()).await;
            return Err(why);
        }
    };
    let export = export_key(conn).map_err(|_| AuthFailure::Protocol)?;
    let (ida, idb) = identities(&export);
    let (state, b) = Spake2::<Ed25519Group>::start_b(&attempt.secret().password(), &ida, &idb);
    // An invalid A ends the try before the host's confirmation is sent: it tested no guess, so it is given back.
    let Ok(key) = state.finish(&a) else {
        attempt.succeeded();
        return Err(AuthFailure::Protocol);
    };
    let t = Transcript { key: &key, export: &export, cert, version, a: &a, b: &b };
    let mut out = vec![0u8];
    out.extend_from_slice(&b);
    out.extend_from_slice(&t.confirm(b"host"));
    send.write_all(&out).await.map_err(|_| AuthFailure::WrongSecret)?;
    let theirs = read_exact(&mut recv, 32, wait).await.ok_or(AuthFailure::WrongSecret)?;
    if !same(&t.confirm(b"joiner"), &theirs) {
        return Err(AuthFailure::WrongSecret);
    }
    attempt.succeeded();
    send.write_all(&[1]).await.map_err(|_| AuthFailure::Protocol)?;
    let _ = send.finish();
    Ok(())
}

/// For tests of a host: a connection on the secret's ALPN with no exchange done (the certificate is not checked).
#[doc(hidden)]
pub async fn connect_unproven(
    addr: std::net::SocketAddr,
    wait: Duration,
) -> Result<(quinn::Endpoint, quinn::Connection), NetError> {
    crate::note_attempt();
    let mut ep = quinn::Endpoint::client("0.0.0.0:0".parse().expect("an address"))?;
    ep.set_default_client_config(crate::tls::client_config(None)?);
    let c = ep.connect(addr, crate::tls::SERVER_NAME).map_err(|e| NetError::Connect(e.to_string()))?;
    let conn = tokio::time::timeout(wait, c)
        .await
        .map_err(|_| NetError::Connect("timed out".into()))?
        .map_err(|e| NetError::Connect(e.to_string()))?;
    Ok((ep, conn))
}

/// For tests of a host: the first half of a joiner's exchange, without the joiner's confirmation. Returns the host's
/// status byte (0: it sent its own confirmation and now waits for the joiner's).
#[doc(hidden)]
pub async fn half_exchange(
    conn: &quinn::Connection,
    secret: Secret,
    version: u16,
    wait: Duration,
) -> Result<(u8, quinn::SendStream, quinn::RecvStream), NetError> {
    let export = export_key(conn)?;
    let (ida, idb) = identities(&export);
    let (_, a) = Spake2::<Ed25519Group>::start_a(&secret.password(), &ida, &idb);
    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| NetError::Connect(e.to_string()))?;
    let mut opening = version.to_le_bytes().to_vec();
    opening.extend_from_slice(&a);
    send.write_all(&opening).await.map_err(|e| NetError::Connect(e.to_string()))?;
    let status = read_exact(&mut recv, 1, wait).await.ok_or_else(|| NetError::Connect("no answer".into()))?;
    if status[0] == 0 {
        read_exact(&mut recv, MSG_LEN + 32, wait).await.ok_or_else(|| NetError::Connect("no answer".into()))?;
    }
    Ok((status[0], send, recv))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(secret: u32) -> RoomCode {
        RoomCode { room: RoomId::from_bits(0xABCDE), secret: Secret::from_bits(secret) }
    }

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([10, 0, 0, n])
    }

    #[test]
    fn right_tries_are_given_back_and_one_address_is_cut_off_after_a_few_wrong_ones() {
        let g = AttemptGuard::new(code(1));
        for _ in 0..10 {
            g.begin(ip(1)).unwrap().succeeded();
        }
        assert_eq!(g.status().failed_tries, 0);
        for _ in 0..Limits::default().failures_per_address {
            drop(g.begin(ip(1)).unwrap());
        }
        assert_eq!(g.begin(ip(1)).unwrap_err(), AuthFailure::Locked, "this address is out");
        let wait = g.locked_for(ip(1)).expect("it has to wait");
        assert!(wait > Duration::from_secs(590) && wait <= Limits::default().address_memory, "{wait:?}");
        assert_eq!(g.locked_for(ip(2)), None);
        assert_eq!(locked_words(Some(600)), locked_words(Some(599)), "rounded up to whole minutes");
        assert!(locked_words(Some(45)).contains("try again in 45 seconds"));
        assert_eq!(g.code(), code(1), "three wrong tries do not renew the code");
        g.begin(ip(2)).unwrap().succeeded();
    }

    #[test]
    fn five_wrong_tries_from_anywhere_renew_the_code_and_the_old_secret_is_dead() {
        let g = AttemptGuard::new(code(1));
        for i in 0..MAX_FAILURES - 1 {
            drop(g.begin(ip(i as u8 + 1)).unwrap());
        }
        assert_eq!(g.code(), code(1));
        drop(g.begin(ip(99)).unwrap());
        let s = g.status();
        assert_ne!(s.code.secret, code(1).secret, "a new secret");
        assert_ne!(s.code.room, code(1).room, "and a new room part (with 2^-20 chance of the same)");
        assert_eq!((s.renewals, s.failed_tries), (1, MAX_FAILURES));
        let t = g.begin(ip(100)).unwrap();
        assert_eq!(t.secret(), s.code.secret, "new tries run against the new code");
        t.succeeded();
    }

    #[test]
    fn no_more_than_five_tries_ever_run_against_one_code() {
        let g = AttemptGuard::new(code(1));
        let under_way: Vec<_> = (0..MAX_FAILURES).map(|i| g.begin(ip(i as u8 + 1)).unwrap()).collect();
        assert_eq!(g.begin(ip(50)).unwrap_err(), AuthFailure::Busy, "the code's tries are all under way");
        // One of them was the host's friend: its try is given back and one more may start.
        let mut under_way = under_way.into_iter();
        under_way.next().unwrap().succeeded();
        let late = g.begin(ip(50)).unwrap();
        drop(under_way);
        assert_eq!(g.code(), code(1), "four wrong, one right, one under way: not yet renewed");
        drop(late);
        assert_eq!(g.status().renewals, 1);
    }

    #[test]
    fn handshakes_are_rate_limited_per_address() {
        let g = AttemptGuard::with_limits(code(1), Limits { handshake_burst: 3, handshakes_per_minute: 1, ..Limits::default() });
        assert!((0..3).all(|_| g.allow_handshake(ip(1))));
        assert!(!g.allow_handshake(ip(1)), "the burst is used up");
        assert!(g.allow_handshake(ip(2)), "another address is not affected");
    }

    #[test]
    fn a_code_is_kept_in_a_file_and_stays_in_range() {
        let dir = std::env::temp_dir().join(format!("ob-net-secret-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("s");
        let a = RoomCode::load_or_create(&f).unwrap();
        assert_eq!(RoomCode::load_or_create(&f).unwrap(), a);
        assert!(a.secret.bits() < 1 << SECRET_BITS && a.room.bits() < 1 << ROOM_BITS);
        RoomCode::mark_used(&f).unwrap();
        assert_eq!(RoomCode::load_or_create(&f).unwrap(), a, "the game still reads it");
        let b = RoomCode::for_next_session(&f).unwrap();
        assert_ne!(b, a, "a used code is replaced");
        assert_eq!(RoomCode::for_next_session(&f).unwrap(), b, "and a fresh one is kept");
        // The 0.10.1 file held the secret alone: it is kept and a room part is added.
        std::fs::write(&f, "12345 used\n").unwrap();
        let c = RoomCode::load_or_create(&f).unwrap();
        assert_eq!(c.secret, Secret::from_bits(12345));
        assert_eq!(RoomCode::load_or_create(&f).unwrap(), c, "the added room part is kept");
        assert_ne!(RoomCode::for_next_session(&f).unwrap(), c, "and the used mark too");
        std::fs::write(&f, "99999999999").unwrap();
        assert!(RoomCode::load_or_create(&f).is_err());
        std::fs::write(&f, "1 99999999").unwrap();
        assert!(RoomCode::load_or_create(&f).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ---- over real QUIC on the loopback ----------------------------------------------------------------------------

    use crate::{Auth, JoinCode, ServerIdentity, connect_raw, listen, tls};
    use std::net::SocketAddr;
    use std::sync::Arc;

    const WAIT: Duration = Duration::from_secs(5);

    /// A host that takes one connection and says how it went.
    fn host(
        guard: Arc<AttemptGuard>,
    ) -> (SocketAddr, tokio::sync::oneshot::Receiver<Result<(), AuthFailure>>, quinn::Endpoint) {
        let id = ServerIdentity::generate().unwrap();
        let ep = listen("127.0.0.1:0".parse().unwrap(), &id, None).unwrap();
        let addr = ep.local_addr().unwrap();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let e2 = ep.clone();
        tokio::spawn(async move {
            let conn = e2.accept().await.unwrap().await.unwrap();
            let r = authenticate_host(&conn, &guard, &id.cert_hash(), WAIT).await;
            let _ = tx.send(r);
            tokio::time::sleep(Duration::from_millis(300)).await;
        });
        (addr, rx, ep)
    }

    fn rt() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
    }

    #[test]
    fn the_right_secret_is_accepted_and_a_wrong_one_is_not_and_is_counted() {
        rt().block_on(async {
            let guard = Arc::new(AttemptGuard::new(code(123_456_789)));
            let (addr, done, _ep) = host(guard.clone());
            let (_cep, conn) = connect_raw(&JoinCode::with_secret(addr, code(123_456_789).secret), None, WAIT)
                .await
                .expect("the right secret joins");
            assert!(peer_fingerprint(&conn).is_some());
            assert_eq!(done.await.unwrap(), Ok(()));
            assert_eq!(guard.status().failed_tries, 0);

            let (addr, done, _ep) = host(guard.clone());
            let wrong = connect_raw(&JoinCode::with_secret(addr, Secret::from_bits(123_456_788)), None, WAIT).await;
            let e = wrong.err().expect("a wrong secret must not connect").to_string();
            assert!(e.contains("the code is wrong"), "{e}");
            assert_eq!(done.await.unwrap(), Err(AuthFailure::WrongSecret));
            assert_eq!(guard.status().failed_tries, 1, "the wrong try stays counted; the right one was given back");
        });
    }

    #[test]
    fn a_host_out_of_tries_for_this_address_says_so_and_counts_nothing_more() {
        rt().block_on(async {
            let guard = Arc::new(AttemptGuard::new(code(42)));
            for _ in 0..Limits::default().failures_per_address {
                drop(guard.begin(IpAddr::from([127, 0, 0, 1])).unwrap());
            }
            let (addr, done, _ep) = host(guard.clone());
            let e = connect_raw(&JoinCode::with_secret(addr, code(42).secret), None, WAIT).await.err().unwrap();
            assert!(e.to_string().contains("not taking tries from here"), "{e}");
            assert!(e.to_string().contains("try again in 10 minutes"), "the host says how long: {e}");
            assert_eq!(done.await.unwrap(), Err(AuthFailure::Locked));
            assert_eq!(guard.status().failed_tries, 3);
        });
    }

    #[test]
    fn another_protocol_version_is_refused_with_words_and_not_counted() {
        rt().block_on(async {
            let guard = Arc::new(AttemptGuard::new(code(7)));
            let (addr, done, _ep) = host(guard.clone());
            let mut ep = quinn::Endpoint::client("0.0.0.0:0".parse().unwrap()).unwrap();
            ep.set_default_client_config(tls::client_config(None).unwrap());
            let conn = ep.connect(addr, tls::SERVER_NAME).unwrap().await.unwrap();
            let e = authenticate_joiner_as(&conn, code(7).secret, PROTOCOL_VERSION - 1, WAIT).await.unwrap_err();
            assert!(e.to_string().contains("another Overbright version"), "{e}");
            assert_eq!(done.await.unwrap(), Err(AuthFailure::Version(PROTOCOL_VERSION - 1)));
            // This build's own words say which side is older.
            assert!(version_refusal(PROTOCOL_VERSION + 1, PROTOCOL_VERSION).starts_with("This game is older than the host"));
            assert!(version_refusal(PROTOCOL_VERSION - 1, PROTOCOL_VERSION).starts_with("The host is older than this game"));
            assert_eq!(guard.status().failed_tries, 0);
        });
    }

    /// A man in the middle with its own certificate and its own TLS session to each end, passing the joiner's messages
    /// to the real host and the host's back, unchanged (what a relay that ends the encryption could do). The two TLS
    /// sessions and certificates differ, so the confirmations do not match: neither end accepts, even though the
    /// joiner has the right secret.
    #[test]
    fn a_relay_bridging_two_tls_sessions_fails_the_confirmation_at_both_ends() {
        rt().block_on(async {
            let secret = code(777_777).secret;
            let (host_addr, host_done, _host_ep) = host(Arc::new(AttemptGuard::new(code(777_777))));
            let mitm = listen("127.0.0.1:0".parse().unwrap(), &ServerIdentity::generate().unwrap(), None).unwrap();
            let mitm_addr = mitm.local_addr().unwrap();
            let relay = tokio::spawn(async move {
                let from_joiner = mitm.accept().await.unwrap().await.unwrap();
                let (mut j_send, mut j_recv) = from_joiner.accept_bi().await.unwrap();
                let mut ep = quinn::Endpoint::client("0.0.0.0:0".parse().unwrap()).unwrap();
                ep.set_default_client_config(tls::client_config(None).unwrap());
                let to_host = ep.connect(host_addr, tls::SERVER_NAME).unwrap().await.unwrap();
                let (mut h_send, mut h_recv) = to_host.open_bi().await.unwrap();
                let mut opening = vec![0u8; 2 + MSG_LEN];
                j_recv.read_exact(&mut opening).await.unwrap();
                h_send.write_all(&opening).await.unwrap();
                let mut reply = vec![0u8; 1 + MSG_LEN + 32];
                h_recv.read_exact(&mut reply).await.unwrap();
                assert_eq!(reply[0], 0, "the host went on with the exchange");
                j_send.write_all(&reply).await.unwrap();
                let mut c = [0u8; 32];
                let joiner_confirmed = j_recv.read_exact(&mut c).await.is_ok();
                if joiner_confirmed {
                    let _ = h_send.write_all(&c).await;
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
                joiner_confirmed
            });
            let r = connect_raw(&JoinCode::with_secret(mitm_addr, secret), None, WAIT).await;
            let e = r.err().expect("the joiner must not accept a host that is not the one it reached by the secret");
            assert!(e.to_string().contains("the code is wrong"), "{e}");
            let h = tokio::time::timeout(WAIT, host_done).await.unwrap().unwrap();
            assert_eq!(h, Err(AuthFailure::WrongSecret), "the real host must not accept the relayed proof");
            assert!(!relay.await.unwrap(), "the joiner never sent its confirmation through the relay");
        });
    }

    #[test]
    fn a_swapped_host_with_another_secret_is_not_accepted_either() {
        rt().block_on(async {
            let (addr, done, _ep) = host(Arc::new(AttemptGuard::new(code(1))));
            let c = JoinCode { addr, auth: Auth::Secret(Secret::from_bits(2)) };
            assert!(connect_raw(&c, None, WAIT).await.is_err());
            assert!(done.await.unwrap().is_err());
        });
    }
}
