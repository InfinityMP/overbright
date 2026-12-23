//! The Hub on QUIC.

use crate::hub::{ConnId, Hub, Out, ServerConfig};
use crate::outbox::PoseOutbox;
use ob_net::quinn;
use ob_net::{AttemptGuard, CodeStatus, JoinCode, Limits, LinkProfile, RoomCode, RoomId, ServerIdentity};
use ob_net_proto::codec::{decode_control, decode_datagram, encode_control, encode_datagram};
use ob_net_proto::*;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use crate::admin::live::AdminEv;
use ob_net_proto::admin::{Health, HealthWarning, Rendezvous};

/// Why the server did not start.
#[derive(Debug)]
pub enum ServerError {
    Net(ob_net::NetError),
    Io(std::io::Error),
}

impl std::fmt::Display for ServerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServerError::Net(e) => e.fmt(f),
            ServerError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ServerError {}

impl From<ob_net::NetError> for ServerError {
    fn from(e: ob_net::NetError) -> Self {
        ServerError::Net(e)
    }
}

impl From<std::io::Error> for ServerError {
    fn from(e: std::io::Error) -> Self {
        ServerError::Io(e)
    }
}

/// How to start a server.
pub struct Server {
    /// Where to listen (port 0: any free port).
    pub bind: SocketAddr,
    /// `None`: a fresh identity (a new join code each start).
    pub identity: Option<ServerIdentity>,
    pub config: ServerConfig,
    /// Tests: the seeded lossy link this server sends through.
    pub link: Option<LinkProfile>,
    /// Tests: the QUIC idle time of this server's game connections ([`ob_net::set_endpoint_idle`]; not with
    /// [`Self::verified`]). `None` (the default): the process's own.
    pub idle: Option<std::time::Duration>,
    /// Connections from one address at a time.
    pub max_per_ip: usize,
    /// The room code (room part and secret). `None`: a new one each start (see [`ob_net::RoomCode::load_or_create`]
    /// to keep one). After five wrong tries the server renews it ([`ServerHandle::code_status`]).
    pub code: Option<RoomCode>,
    /// The limits on tries per address and on handshakes per address.
    pub limits: Limits,
    /// Whether a long code (the certificate's fingerprint, no secret) joins as a new player. Those joiners are not
    /// asked for the secret, and the fingerprint is not secret (anybody who connects sees the certificate), so a
    /// server that takes them lets in anybody who can reach it, as in 0.10.0. Off: a pinned connection may only take
    /// its old slot back with its resume token ([`ob_net::Client::resume_code`]); new players need the secret.
    pub accept_long_codes: bool,
    /// The UDP port that answers "who hosts here" on the local network (0: any free port; `None`: not at all). A
    /// port in use is skipped quietly.
    pub discovery: Option<u16>,
    /// Meeting servers to register the room part with (see [`ob_net::rendezvous`]), dialled from the socket the server
    /// listens on. The first one that answers grants the room part; the others (the same server's other address, an
    /// IPv6 one beside the IPv4 one) add this host's address as seen from there. Empty: none (the default; the game
    /// contains no address, the player types one).
    pub rendezvous: Vec<SocketAddr>,
    /// A relay (`ob-server --relay`; the first meeting server above, whose registration token the relay checks) that
    /// players who cannot reach this host directly connect through. The same socket serves both: a relayed joiner
    /// appears to the server under an address of its own, so [`Server::max_per_ip`] counts joiners, not the relay.
    /// `None`: no relay (the default).
    pub relay: Option<SocketAddr>,
    /// A successor taking a room over (#719): the room part and the handover token the host's registration had at the
    /// meeting server (`Client::handover_token`), used for the first registration instead of asking for a new room
    /// part. The meeting server refuses it without the right token, and the code ([`Server::code`]) must carry that
    /// room part.
    pub takeover: Option<(RoomId, [u8; 16])>,
    /// A successor taking a room over (#719): the players of the room the host left (`Client::handover_state`), who may
    /// take their slots back with the resume token they hold, and the player (this server's own) that is the room's
    /// host once it is back.
    pub seed: Option<(HandoverRoster, u32)>,
    /// The race the room was running when the previous host left (#720), put back with the room. Its times are on the
    /// previous host's clock, which this server's clock goes on from ([`Self::clock_base_us`]).
    pub race_seed: Option<RaceCarry>,
    /// What this server's clock reads when it starts, microseconds (default 0). A successor sets the previous host's
    /// clock here, so go times and reports keep their meaning (#720).
    pub clock_base_us: u64,
    /// The limits on server-info questions (#758); answered only with [`ServerConfig::server_query`] on.
    pub query_limits: crate::query::QueryLimits,
    /// Verified play (challenges and rankings) on this server's own socket (#991): the socket also answers the
    /// verified-play ALPN and hands those connections here. `None` (the default): it answers the game's protocol only.
    /// The door's service must have been started with this server's [`Self::identity`].
    pub verified: Option<crate::verified::VerifiedDoor>,
    /// The admin's moderation state (#1079, [`crate::admin::Admin::open`]): its bans and mutes hold from the start
    /// and its timed ones end on the hub's tick. `None` (the default): an empty state in memory.
    pub admin: Option<crate::admin::Admin>,
    /// The admin protocol's local socket (#1079, [`crate::admin::socket`]). A socket that cannot be opened (an unsafe
    /// folder, another server on it) is one log line; the game server still starts. `None` (the default): no socket.
    pub admin_socket: Option<crate::admin::socket::SocketConfig>,
    /// The admin protocol's key way (#1079 L6, [`crate::admin::remote`]): remote operators with keys on this server's
    /// own port, told apart by their ALPN. `None` (the default): the admin ALPN is never offered.
    pub admin_remote: Option<crate::admin::remote::RemoteConfig>,
}

/// An open admin socket (none on Windows yet).
#[cfg(unix)]
type AdminSock = crate::admin::socket::AdminSocket;
#[cfg(not(unix))]
type AdminSock = std::convert::Infallible;

fn open_admin_socket(cfg: Option<&crate::admin::socket::SocketConfig>) -> Option<AdminSock> {
    match crate::admin::socket::open(cfg?) {
        Ok(s) => Some(s),
        Err(e) => {
            log::warn!("{e}");
            None
        }
    }
}

#[cfg(unix)]
fn admin_socket_path(s: &AdminSock) -> std::path::PathBuf {
    s.path().to_path_buf()
}
#[cfg(not(unix))]
fn admin_socket_path(s: &AdminSock) -> std::path::PathBuf {
    match *s {}
}

/// How the registration with the meeting server stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RvStatus {
    /// No meeting server is set.
    Off,
    /// Dialling (the first time, or again after the connection was lost or the code renewed).
    Connecting,
    /// Registered: the room part now in the code, the addresses the meeting server will hand out, and the handover
    /// token ([`ob_net::rendezvous::Registered::token`]).
    Registered { room: RoomId, seen_as: Vec<SocketAddr>, token: [u8; 16] },
    /// The last attempt failed (it is repeated).
    Failed(String),
}

impl Server {
    pub fn new(bind: SocketAddr) -> Self {
        Self {
            bind,
            identity: None,
            config: ServerConfig::default(),
            link: None,
            idle: None,
            max_per_ip: 8,
            code: None,
            limits: Limits::default(),
            accept_long_codes: true,
            discovery: Some(ob_net::discovery::DISCOVERY_PORT),
            rendezvous: Vec::new(),
            relay: None,
            takeover: None,
            seed: None,
            race_seed: None,
            clock_base_us: 0,
            query_limits: crate::query::QueryLimits::default(),
            verified: None,
            admin: None,
            admin_socket: None,
            admin_remote: None,
        }
    }

    /// Starts the server on a thread of its own and returns at once.
    pub fn start(self) -> Result<ServerHandle, ServerError> {
        let identity = match self.identity {
            Some(i) => i,
            None => ServerIdentity::generate()?,
        };
        let fingerprint = identity.fingerprint();
        if self.verified.as_ref().is_some_and(|d| d.cert_hash() != identity.cert_hash()) {
            return Err(std::io::Error::other("verified play was started with another certificate than this server's").into());
        }
        let code = self.code.unwrap_or_else(RoomCode::generate);
        let auth = Arc::new(Auth {
            guard: AttemptGuard::with_limits(code, self.limits),
            cert_hash: identity.cert_hash(),
            accept_long_codes: self.accept_long_codes,
            rtts: Default::default(),
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let stats = Arc::new(LiveStats::default());
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (bind, cfg, link, per_ip, st) = (self.bind, self.config, self.link, self.max_per_ip, stats.clone());
        let stats2 = stats.clone();
        let (auth2, discovery) = (auth.clone(), self.discovery);
        let rv_list = self.rendezvous;
        let (takeover, seed) = (self.takeover, (self.seed, self.race_seed, self.clock_base_us, self.admin));
        let crash = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let crash2 = crash.clone();
        let rv_status = Arc::new(Mutex::new(if rv_list.is_empty() { RvStatus::Off } else { RvStatus::Connecting }));
        let rv_status2 = rv_status.clone();
        let relay_via = self.relay;
        let idle = self.idle;
        let relay_slot: Arc<Mutex<Option<ob_net::RelayHandle>>> = Arc::default();
        let relay_slot2 = relay_slot.clone();
        let (disc_tx, disc_rx) = std::sync::mpsc::channel();
        let query_state = crate::query::QueryState::with_counter(stats.query_players.clone(), cfg.max_players, cfg.name.clone())
            .with_features(cfg.offered_features());
        let query_hook = cfg.server_query.then(|| crate::query::hook(query_state, self.query_limits));
        let door = self.verified;
        // The key way's door: built with this identity, so the admin ALPN's handshakes show the players' certificate.
        let admin_door = match self.admin_remote {
            Some(rc) => Some(crate::admin::remote::AdminDoor::new(rc, &identity, door.is_some())?),
            None => None,
        };
        let admin_sock = open_admin_socket(self.admin_socket.as_ref());
        let admin_path = admin_sock.as_ref().map(admin_socket_path);
        let thread = std::thread::Builder::new().name("ob-server".into()).spawn(move || {
            rt.block_on(async move {
                // With a meeting server, the listening socket also punches (and relays when a relay is set); without
                // one it is the plain endpoint of 0.10.0.
                let mut punch: Option<ob_net::PunchHandle> = None;
                let listened = if rv_list.is_empty() {
                    match relay_via {
                        None => ob_net::listen_queryable(bind, &identity, link, query_hook.clone()),
                        Some(via) => ob_net::listen_relayed_q(bind, &identity, link, via, query_hook.clone()).map(|(ep, h)| {
                            *relay_slot2.lock().unwrap_or_else(|e| e.into_inner()) = Some(h);
                            ep
                        }),
                    }
                } else {
                    ob_net::listen_meeting_q(bind, &identity, link, relay_via, query_hook.clone()).map(|(ep, p, h)| {
                        *relay_slot2.lock().unwrap_or_else(|e| e.into_inner()) = h;
                        punch = Some(p);
                        ep
                    })
                };
                let listened = match (listened, &door) {
                    (Ok(ep), Some(_)) => ob_net::answer_verified_too(&ep, &identity).map(|()| ep),
                    (l, _) => l,
                };
                let listened = match (listened, idle) {
                    (Ok(ep), Some(idle)) => ob_net::set_endpoint_idle(&ep, &identity, idle).map(|()| ep),
                    (l, _) => l,
                };
                match listened {
                    Ok(ep) => {
                        let addr = ep.local_addr();
                        let port = addr.as_ref().ok().map(|a| a.port());
                        let _ = ready_tx.send(addr.map_err(ob_net::NetError::from));
                        let disc = match (discovery, port) {
                            (Some(p), Some(a)) => answer_discovery(p, a, auth2.clone(), stats2.lan.clone()),
                            _ => None,
                        };
                        let _ = disc_tx.send(disc.as_ref().map(|d| d.0));
                        let rv_task = (!rv_list.is_empty())
                            .then(|| tokio::spawn(keep_registered(ep.clone(), rv_list, fingerprint, auth2.clone(), rv_status2.clone(), punch.clone(), takeover)));
                        let hello = relay_via.is_some().then(|| tokio::spawn(keep_relay_hello(relay_slot2.clone(), rv_status2.clone())));
                        serve(ep, cfg, per_ip, st, auth2, (door, admin_door), rv_status2.clone(), seed, admin_sock, crash2, stop_rx).await;
                        if let Some(t) = hello {
                            t.abort();
                        }
                        if let Some((_, t)) = disc {
                            t.abort();
                        }
                        if let Some(t) = rv_task {
                            t.abort();
                        }
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
        })?;
        let addr = ready_rx.recv().map_err(|_| std::io::Error::other("server thread ended"))??;
        let discovery_port = disc_rx.recv().ok().flatten();
        Ok(ServerHandle { addr, fingerprint, auth, discovery_port, stop: Some(stop_tx), thread: Some(thread), stats, rv_status, relay: relay_slot, crash, admin_path })
    }
}

/// What proves a joiner to this host.
struct Auth {
    /// The room code and its tries.
    guard: AttemptGuard,
    /// The SHA-256 of this server's certificate, which the joiner's proof covers.
    cert_hash: [u8; 32],
    accept_long_codes: bool,
    /// The open connections' round-trip times, which the admin's players list shows.
    rtts: crate::admin::rtt::Rtts,
}

/// Answers "who hosts room R here" questions for the current room part on a UDP port of its own. Returns the port and
/// the task (to stop it), or None when the port is taken.
/// The lobby query (#744) is answered from `lan`, the room's lobby game as the server's last tick saw it; both
/// questions go through one [`ob_net::discovery::AnswerLimiter`] and are answered to private addresses only.
fn answer_discovery(
    port: u16,
    listen_port: u16,
    auth: Arc<Auth>,
    lan: Arc<Mutex<Option<ob_net::discovery::LanGame>>>,
) -> Option<(u16, tokio::task::JoinHandle<()>)> {
    let std_sock = ob_net::discovery::bind_answering(port).ok()?;
    std_sock.set_nonblocking(true).ok()?;
    let bound = std_sock.local_addr().ok()?.port();
    let sock = tokio::net::UdpSocket::from_std(std_sock).ok()?;
    use std::io::ErrorKind;
    let task = tokio::spawn(async move {
        let mut buf = [0u8; ob_net::discovery::READ_LEN];
        let mut limiter = ob_net::discovery::AnswerLimiter::new(Instant::now());
        loop {
            let (n, from) = match sock.recv_from(&mut buf).await {
                Ok(x) => x,
                // An ICMP error for an earlier answer (the asker went away) is not the socket's end.
                Err(e) if matches!(e.kind(), ErrorKind::ConnectionRefused | ErrorKind::ConnectionReset) => continue,
                // Nor is a packet larger than the buffer, which Windows reports as an error (WSAEMSGSIZE).
                Err(e) if ob_net::discovery::oversized(&e) => continue,
                Err(_) => break,
            };
            let game = lan.lock().unwrap_or_else(|e| e.into_inner()).clone();
            let room = auth.guard.code().room;
            let now = Instant::now();
            let (game, port) = (game.as_ref(), listen_port);
            if let Some(a) = ob_net::discovery::answer(&buf[..n], from, room, game, port, &mut limiter, now) {
                let _ = sock.send_to(&a, from).await;
            }
        }
    });
    Some((bound, task))
}

/// Keeps the room part registered with the meeting servers, from the socket the server listens on: registers, watches
/// the connection and the code (a renewed code has a new room part: it is registered again), and tries again when
/// the connection is lost.
/// Tells the relay this socket is the host of the registered room: at once when the registration is new, then every
/// few seconds (the relay forgets a host it has not heard from).
async fn keep_relay_hello(slot: Arc<Mutex<Option<ob_net::RelayHandle>>>, status: Arc<Mutex<RvStatus>>) {
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut since = 0u32;
    let mut last: Option<(RoomId, [u8; 16])> = None;
    loop {
        tick.tick().await;
        let now = match &*status.lock().unwrap_or_else(|e| e.into_inner()) {
            RvStatus::Registered { room, token, .. } => Some((*room, *token)),
            _ => None,
        };
        let Some(now) = now else {
            last = None;
            continue;
        };
        since += 1;
        if last != Some(now) || since >= 5 {
            let h = slot.lock().unwrap_or_else(|e| e.into_inner()).clone();
            if let Some(h) = h {
                h.host_hello(now.0, now.1);
            }
            last = Some(now);
            since = 0;
        }
    }
}

async fn keep_registered(
    ep: quinn::Endpoint,
    list: Vec<SocketAddr>,
    fingerprint: [u8; ob_net::FINGERPRINT_LEN],
    auth: Arc<Auth>,
    status: Arc<Mutex<RvStatus>>,
    punch: Option<ob_net::PunchHandle>,
    mut takeover: Option<(RoomId, [u8; 16])>,
) {
    use ob_net::rendezvous::{Mode, RegisterRequest, RvError, register};
    let set = |s: RvStatus| *status.lock().unwrap_or_else(|e| e.into_inner()) = s;
    let timeout = Duration::from_secs(5);
    let mut backoff = Duration::from_secs(1);
    loop {
        let renewals = auth.guard.status().renewals;
        let mut held: Vec<ob_net::rendezvous::Registration> = Vec::new();
        let mut last_err = String::new();
        for rv in &list {
            let req = match held.first() {
                None => match takeover {
                    Some((room, token)) => RegisterRequest { mode: Mode::Takeover, room, fingerprint, token },
                    None => RegisterRequest { mode: Mode::New, room: auth.guard.code().room, fingerprint, token: [0; 16] },
                },
                Some(p) => RegisterRequest { mode: Mode::Add, room: p.granted.room, fingerprint, token: p.granted.token },
            };
            match register(&ep, *rv, req, timeout).await {
                Ok(r) => {
                    if held.is_empty() {
                        takeover = None;
                    }
                    if held.is_empty() && r.granted.room != auth.guard.code().room {
                        auth.guard.adopt_room(r.granted.room);
                    }
                    held.push(r);
                }
                Err(e) => {
                    // A takeover the meeting server refused is not tried again (the room part is lost: a new one is asked
                    // for); one that did not get through (the network) is.
                    if held.is_empty() && matches!(e, RvError::Refused(_)) {
                        takeover = None;
                    }
                    log::info!("online: meeting server {rv}: {e}");
                    last_err = format!("{rv}: {e}");
                }
            }
        }
        if held.is_empty() {
            set(RvStatus::Failed(last_err));
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_secs(30));
            continue;
        }
        backoff = Duration::from_secs(1);
        // The meeting server tells this host when a joiner asks for a punch: punch towards it from the listening
        // socket (the one the router maps for the address joiners were given).
        let notices: Vec<_> = held
            .iter()
            .filter_map(|h| {
                let p = punch.clone()?;
                Some(tokio::spawn(ob_net::rendezvous::serve_notices(h.conn.clone(), move |n| {
                    log::info!("online: punching towards a joiner at {}", n.peer);
                    p.punch(n.id, vec![n.peer]);
                })))
            })
            .collect();
        set(RvStatus::Registered {
            room: held[0].granted.room,
            seen_as: held.iter().map(|h| h.granted.observed).collect(),
            token: held[0].granted.token,
        });
        // Until a connection is lost (or the day is over: the meeting server ends it), or the code is renewed.
        loop {
            tokio::time::sleep(Duration::from_millis(300)).await;
            if held.iter().any(|h| h.conn.close_reason().is_some()) || auth.guard.status().renewals != renewals {
                break;
            }
        }
        for h in &held {
            h.conn.close(0u32.into(), b"");
        }
        for t in notices {
            t.abort();
        }
        set(RvStatus::Connecting);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// Numbers for logs and the Host game's UI.
#[derive(Default)]
struct LiveStats {
    players: AtomicUsize,
    /// The players now, as the server-info query says it.
    query_players: Arc<std::sync::atomic::AtomicU16>,
    rooms: AtomicUsize,
    conns: AtomicUsize,
    kicks: AtomicUsize,
    /// Bytes of messages written to players, control and datagrams (#763: what the server relays).
    bytes_out: std::sync::atomic::AtomicU64,
    /// Bytes of messages players sent, as they arrived (before the limits).
    bytes_in: std::sync::atomic::AtomicU64,
    /// The lobby game the local network's query is answered with (#744), as of the last tick.
    lan: Arc<Mutex<Option<ob_net::discovery::LanGame>>>,
}

/// A running server.
pub struct ServerHandle {
    addr: SocketAddr,
    fingerprint: [u8; ob_net::FINGERPRINT_LEN],
    auth: Arc<Auth>,
    discovery_port: Option<u16>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    stats: Arc<LiveStats>,
    rv_status: Arc<Mutex<RvStatus>>,
    relay: Arc<Mutex<Option<ob_net::RelayHandle>>>,
    crash: Arc<std::sync::atomic::AtomicBool>,
    admin_path: Option<std::path::PathBuf>,
}

impl ServerHandle {
    /// Where the admin socket is open (`None`: none was asked for, or it could not be opened).
    pub fn admin_socket(&self) -> Option<&std::path::Path> {
        self.admin_path.as_deref()
    }

    /// Tests: the process dies. The server stops answering and says nothing (no kick, no close), as a killed game does;
    /// its thread is left parked.
    #[doc(hidden)]
    pub fn crash(mut self) {
        self.crash.store(true, Ordering::Relaxed);
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.thread.take() {
            std::mem::forget(t);
        }
    }

    /// Whether the relay has accepted this host (`None`: no relay set).
    pub fn relay_accepted(&self) -> Option<bool> {
        self.relay.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|h| h.host_ok())
    }

    /// Relayed joiners this server has an address for (`None`: no relay set).
    pub fn relay_channels(&self) -> Option<usize> {
        self.relay.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|h| h.channels())
    }

    /// How the registration with the meeting server stands.
    pub fn rendezvous_status(&self) -> RvStatus {
        self.rv_status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The address the server listens on (the real port when 0 was asked).
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn fingerprint(&self) -> [u8; ob_net::FINGERPRINT_LEN] {
        self.fingerprint
    }

    /// The short code a player joins with, for the server as reachable at `ip` (the listening port is kept): the
    /// current secret.
    pub fn join_code(&self, ip: IpAddr) -> JoinCode {
        JoinCode::with_secret(SocketAddr::new(ip, self.addr.port()), self.auth.guard.code().secret)
    }

    /// The current room code (a player on the same network joins with it alone).
    pub fn room_code(&self) -> RoomCode {
        self.auth.guard.code()
    }

    /// The current code, how often it was renewed and how many wrong tries were made, for the host's screen.
    pub fn code_status(&self) -> CodeStatus {
        self.auth.guard.status()
    }

    /// The 0.10.0 long code (the certificate's fingerprint): joins only while the server accepts long codes.
    pub fn long_join_code(&self, ip: IpAddr) -> JoinCode {
        JoinCode::new(SocketAddr::new(ip, self.addr.port()), self.fingerprint)
    }

    /// The port the discovery question is answered on (`None`: not answering).
    pub fn discovery_port(&self) -> Option<u16> {
        self.discovery_port
    }

    pub fn players(&self) -> usize {
        self.stats.players.load(Ordering::Relaxed)
    }

    pub fn rooms(&self) -> usize {
        self.stats.rooms.load(Ordering::Relaxed)
    }

    pub fn connections(&self) -> usize {
        self.stats.conns.load(Ordering::Relaxed)
    }

    /// Clients removed for misbehaving since the start.
    pub fn kicks(&self) -> usize {
        self.stats.kicks.load(Ordering::Relaxed)
    }

    /// Bytes of messages players sent the server, and bytes it wrote to them (relayed poses and control messages),
    /// since the start (#763; without QUIC's own bytes).
    pub fn traffic(&self) -> (u64, u64) {
        (self.stats.bytes_in.load(Ordering::Relaxed), self.stats.bytes_out.load(Ordering::Relaxed))
    }

    /// Tells everybody and stops; returns when the server thread has ended.
    pub fn stop(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for ServerHandle {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

enum Ev {
    /// A proven connection; `true`: it may only take an old slot back (a pinned one on a server without long codes).
    /// The last field: the connection's chat-key binding (`ob_net::player_key::room_binding`).
    /// The address the connection comes from closes it (game rooms count by it, #762).
    Connect(ConnId, mpsc::Sender<ConnOut>, bool, u64, Option<[u8; 32]>, IpAddr),
    /// A message and its size on the wire (the frame's payload, the datagram), which the bandwidth allowance counts.
    Control(ConnId, ClientMsg, usize),
    Datagram(ConnId, DatagramUp, usize),
    Malformed(ConnId, bool),
    Disconnect(ConnId),
}

enum ConnOut {
    Frame(Vec<u8>),
    Datagram(Vec<u8>),
    Close,
}

#[allow(clippy::too_many_arguments)]
async fn serve(
    ep: quinn::Endpoint,
    cfg: ServerConfig,
    per_ip: usize,
    stats: Arc<LiveStats>,
    auth: Arc<Auth>,
    (door, admin_door): (Option<crate::verified::VerifiedDoor>, Option<crate::admin::remote::AdminDoor>),
    rv_status: Arc<Mutex<RvStatus>>,
    seed: (Option<(HandoverRoster, u32)>, Option<RaceCarry>, u64, Option<crate::admin::Admin>),
    admin_sock: Option<AdminSock>,
    crash: Arc<std::sync::atomic::AtomicBool>,
    mut stop: tokio::sync::oneshot::Receiver<()>,
) {
    let origin = Instant::now();
    let max_conns = cfg.max_players * 2;
    let budget = JoinBudget {
        step: Duration::from_micros(cfg.hello_timeout_us),
        cap: Duration::from_micros(cfg.join_cap_us),
        close_wait: Duration::from_micros(cfg.close_wait_us),
        close_linger: Duration::from_micros(cfg.close_linger_us),
    };
    let (ev_tx, mut ev_rx) = mpsc::channel::<Ev>(4096);
    let ban_file = cfg.ban_file.clone();
    // Chat reports (#761): a sink only when the operator named a place for them; otherwise nothing is started.
    let reports = crate::report::ReportSink::start(&cfg.reports);
    let mut hub = Hub::new(cfg);
    let mut bans = BanFile::default();
    let (seed, race_seed, base, admin) = seed;
    let now = |o: &Instant| base + o.elapsed().as_micros() as u64;
    // The admin's times are Unix ms: the hub's clock is tied to the wall clock at every tick (#1079).
    let unix_ms = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    hub.admin_clock(now(&origin), unix_ms());
    if let Some(a) = admin {
        hub.set_admin(a, now(&origin));
    }
    hub.admin.rtts = auth.rtts.clone();
    // From here the admin's audit lines and state file are written on a thread of their own (#1079): a slow disk holds
    // up only the admin waiting for an answer, never the players. `admin_waiting`: the action whose line is out.
    let mut written_rx = hub.admin_start_writer();
    // The `start` line of the audit log (after the log is open and the writer runs).
    hub.admin_server_line(ob_net_proto::admin::Act::Start, now(&origin));
    let mut admin_waiting: Option<tokio::sync::oneshot::Sender<ob_net_proto::admin::AdminDown>> = None;
    if let Some((r, host)) = &seed {
        hub.seed(r, *host, now(&origin));
    }
    if let Some(c) = race_seed {
        hub.seed_race(c);
    }
    let mut outs: HashMap<ConnId, mpsc::Sender<ConnOut>> = HashMap::new();
    let mut outbox = PoseOutbox::new(hub.config().pose_batch_us);
    let next_id = AtomicU64::new(1);
    let open = Arc::new(AtomicUsize::new(0));
    let per_ip_open: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    // The admin sessions (#1079): their requests come on a channel of their own and are answered in the hub's step;
    // `admin_tx` is kept here so the channel never ends while the server runs.
    let (admin_tx, mut admin_rx) = mpsc::channel::<AdminEv>(256);
    let mut live = crate::admin::live::Live::default();
    let mut side = HealthSide::new();
    #[cfg(unix)]
    let (admin_task, admin_sock) = match admin_sock {
        Some(s) => match s.listener.try_clone() {
            Ok(l) => (Some(tokio::spawn(crate::admin::session::listen(l, s.cfg.clone(), admin_tx.clone()))), Some(s)),
            Err(e) => {
                log::warn!("admin: the admin socket {} cannot be served: {e}", s.path().display());
                (None, Some(s))
            }
        },
        None => (None, None),
    };
    #[cfg(not(unix))]
    let _ = admin_sock;
    let mut keys_due = Instant::now();
    let mut key_lines: Vec<(ob_net_proto::admin::Act, crate::admin::keys::OperatorKey)> = Vec::new();

    loop {
        tokio::select! {
            _ = &mut stop => break,
            incoming = ep.accept() => {
                let Some(incoming) = incoming else { break };
                let ip = incoming.remote_address().ip();
                if !incoming.remote_address_validated() {
                    let _ = incoming.retry();
                    continue;
                }
                // The address is proven (it answered the retry): rate-limit its handshakes before any work is done.
                if !auth.guard.allow_handshake(ip) {
                    incoming.refuse();
                    continue;
                }
                let ok = open.load(Ordering::Relaxed) < max_conns && {
                    let mut m = per_ip_open.lock().unwrap_or_else(|e| e.into_inner());
                    let n = m.entry(ip).or_insert(0);
                    if *n < per_ip { *n += 1; true } else { false }
                };
                if !ok {
                    incoming.refuse();
                    continue;
                }
                open.fetch_add(1, Ordering::Relaxed);
                let (cid, tx, open2, ips, auth2) = (next_id.fetch_add(1, Ordering::Relaxed), ev_tx.clone(), open.clone(), per_ip_open.clone(), auth.clone());
                let door2 = door.clone();
                let admin2 = admin_door.as_ref().and_then(|d| d.config_for(ip).map(|c| (d.clone(), c, admin_tx.clone())));
                tokio::spawn(async move {
                    connection(incoming, cid, tx, budget, auth2, door2, admin2).await;
                    open2.fetch_sub(1, Ordering::Relaxed);
                    let mut m = ips.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(n) = m.get_mut(&ip) {
                        *n = n.saturating_sub(1);
                        if *n == 0 { m.remove(&ip); }
                    }
                });
            }
            ev = ev_rx.recv() => {
                let Some(ev) = ev else { break };
                let t = now(&origin);
                match ev {
                    Ev::Connect(cid, tx, resume_only, rtt_us, binding, ip) => {
                        outs.insert(cid, tx);
                        if resume_only { hub.connect_resume_only(cid, t, rtt_us) } else { hub.connect_with_rtt(cid, t, rtt_us) }
                        if let Some(b) = binding { hub.bind(cid, b) }
                        hub.peer(cid, ip);
                    }
                    Ev::Control(cid, m, len) => {
                        stats.bytes_in.fetch_add(len as u64, Ordering::Relaxed);
                        hub.control_sized(cid, m, len, t)
                    }
                    Ev::Datagram(cid, d, len) => {
                        stats.bytes_in.fetch_add(len as u64, Ordering::Relaxed);
                        hub.datagram_sized(cid, d, len, t)
                    }
                    Ev::Malformed(cid, fatal) => hub.malformed(cid, fatal, t),
                    Ev::Disconnect(cid) => { outs.remove(&cid); outbox.forget(cid); hub.disconnect(cid, t); }
                }
                let more = !ev_rx.is_empty();
                dispatch(&mut hub, &mut outs, &stats, reports.as_ref(), &mut outbox, more, now(&origin));
            }
            // While a line or the state file is out with the writer, admin requests wait in their channel: an action
            // is decided and applied with no other admin change in between. Players are never held.
            a = admin_rx.recv(), if !hub.admin_writing() => {
                let Some(a) = a else { continue };
                let t = now(&origin);
                let ban_failing = bans.failing;
                let mut facts = || side.facts(&stats, &ev_tx, &rv_status, reports.as_ref(), origin, ban_failing);
                admin_event(&mut hub, &mut live, a, t, &mut facts, admin_door.as_ref(), &mut admin_waiting);
                live.push(hub.take_admin_events());
                dispatch(&mut hub, &mut outs, &stats, reports.as_ref(), &mut outbox, false, now(&origin));
            }
            w = async { match written_rx.as_mut() { Some(rx) => rx.recv().await, None => std::future::pending().await } } => {
                match w {
                    Some(w) => admin_written(&mut hub, w, &mut admin_waiting),
                    None => {
                        // The writer thread ended (a panic): what waited on it failed; later lines fail at once.
                        written_rx = None;
                        for w in hub.admin_writer_lost() {
                            admin_written(&mut hub, w, &mut admin_waiting);
                        }
                    }
                }
                live.push(hub.take_admin_events());
                dispatch(&mut hub, &mut outs, &stats, reports.as_ref(), &mut outbox, false, now(&origin));
            }
            // The far cars' poses that wait for company leave when their window is over; with none waiting no timer runs.
            _ = async { match outbox.next_due() {
                Some(t) => tokio::time::sleep(Duration::from_micros(t.saturating_sub(now(&origin)))).await,
                None => std::future::pending().await,
            } } => {
                let mut ready = Vec::new();
                outbox.flush_due(now(&origin), &mut ready);
                send_batches(&outs, &stats, ready);
            }
            _ = tick.tick() => {
                // The meeting server's handover token goes to the room's successor, so only it can take over (#718).
                let token = match &*rv_status.lock().unwrap_or_else(|e| e.into_inner()) {
                    RvStatus::Registered { room, token, .. } => Some((room.bits(), *token)),
                    _ => None,
                };
                hub.set_handover_token(token);
                let code = auth.guard.code();
                hub.set_handover_code(Some((code.room.bits(), code.secret.bits())));
                if let Some(path) = &ban_file {
                    if let Some(m) = bans.poll(path, now(&origin)) {
                        hub.set_moderation(&m, now(&origin));
                    }
                }
                hub.admin_clock(now(&origin), unix_ms());
                // The operator keys file (the key way): read again every quarter second; a revoked key's sessions are
                // told to end at once. Their audit lines wait for the next tick, so the sessions' tasks run first
                // and a slow disk under the audit log never holds a revocation up.
                if let Some(d) = &admin_door {
                    use ob_net_proto::admin::{Act, Actor};
                    let t = now(&origin);
                    for (act, k) in key_lines.drain(..) {
                        hub.admin_key_line(Actor::Server, act, &k.key, Some(k.note), t);
                    }
                    let at = Instant::now();
                    if at >= keys_due {
                        // A fixed beat (no drift by the tick's own length), so a revoked key's sessions end within
                        // a quarter second plus a tick, far inside the promised 2 s even on a busy machine.
                        keys_due = (keys_due + Duration::from_millis(250)).max(at);
                        if let Some((added, removed)) = d.poll() {
                            key_lines.extend(added.into_iter().map(|k| (Act::KeyAdded, k)));
                            key_lines.extend(removed.into_iter().map(|k| (Act::KeyRemoved, k)));
                        }
                    }
                }
                let began = Instant::now();
                hub.tick(now(&origin));
                dispatch(&mut hub, &mut outs, &stats, reports.as_ref(), &mut outbox, false, now(&origin));
                side.tick_took(began.elapsed());
                // Live updates for the admin sessions, at most EVENTS_PER_SEC times a second; never waited on.
                live.push(hub.take_admin_events());
                let t = now(&origin);
                if !live.is_empty() && live.flush_due(t) {
                    if live.wants_rows() {
                        let (p, s) = hub.admin_live_rows(t);
                        live.rows(p, s);
                    }
                    let health = live.wants_health().then(|| {
                        let f = side.facts(&stats, &ev_tx, &rv_status, reports.as_ref(), origin, bans.failing);
                        let mut h = hub.admin_health(t);
                        fill_health(&mut h, &f);
                        if let Some(d) = &admin_door {
                            d.fill_health(&mut h);
                        }
                        h
                    });
                    for sid in live.flush(health.as_ref()) {
                        // Its writer has ended: its task closes the session soon; nothing more is queued for it.
                        live.subscribe(sid, 0);
                    }
                }
                let lan = hub.lan_game();
                let mut slot = stats.lan.lock().unwrap_or_else(|e| e.into_inner());
                if *slot != lan {
                    *slot = lan;
                }
            }
        }
    }
    if crash.load(Ordering::Relaxed) {
        // Tests: a process that died. Nothing is said, nothing answers: the thread stops here for good.
        std::mem::forget(ep);
        loop {
            std::thread::park();
        }
    }
    #[cfg(unix)]
    {
        if let Some(t) = admin_task {
            t.abort();
        }
        if let Some(s) = admin_sock {
            s.remove();
        }
    }
    drop(admin_tx);
    // What is still out with the writer is finished (an action whose line is written is applied and answered), and the
    // session ends already sent get their close lines. The `stop` line goes before the drain (session close lines still follow it).
    // Bounded: a disk that hangs does not hold the stop for long.
    hub.admin_server_line(ob_net_proto::admin::Act::Stop, now(&origin));
    if let Some(rx) = written_rx.as_mut() {
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            while let Ok(a) = admin_rx.try_recv() {
                if let crate::admin::live::AdminEv::Close { .. } = a {
                    let mut facts = HealthFacts::default;
                    admin_event(&mut hub, &mut live, a, now(&origin), &mut facts, admin_door.as_ref(), &mut admin_waiting);
                }
            }
            if !hub.admin_writing() {
                break;
            }
            match tokio::time::timeout(until.saturating_duration_since(Instant::now()), rx.recv()).await {
                Ok(Some(w)) => admin_written(&mut hub, w, &mut admin_waiting),
                _ => {
                    log::warn!("admin: the stop did not wait longer for the audit log and state file writes");
                    break;
                }
            }
        }
    }
    hub.shutdown(now(&origin));
    dispatch(&mut hub, &mut outs, &stats, reports.as_ref(), &mut outbox, false, now(&origin));
    tokio::time::sleep(Duration::from_millis(100)).await;
    ep.close(0u32.into(), b"server closing");
    let _ = tokio::time::timeout(Duration::from_millis(500), ep.wait_idle()).await;
}

/// The operator's ban file as the server last read it (#760): looked at every 2 s, read again when its time or size
/// changed. A file that does not read (or parse) leaves the last list in force and says so in the log once.
#[derive(Default)]
struct BanFile {
    next_us: u64,
    seen: Option<(Option<std::time::SystemTime>, u64)>,
    loaded: bool,
    /// The last read failed (the admin's health warning).
    failing: bool,
}

impl BanFile {
    fn poll(&mut self, path: &std::path::Path, now: u64) -> Option<crate::trust::Moderation> {
        if self.loaded && now < self.next_us {
            return None;
        }
        self.next_us = now + 2_000_000;
        let stamp = std::fs::metadata(path).ok().map(|m| (m.modified().ok(), m.len()));
        if self.loaded && stamp == self.seen {
            return None;
        }
        self.seen = stamp;
        self.loaded = true;
        match std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| crate::trust::Moderation::parse(&t)) {
            Ok(m) => {
                self.failing = false;
                Some(m)
            }
            Err(e) => {
                log::warn!("ban file {}: {e} (the last list stays in force)", path.display());
                self.failing = true;
                None
            }
        }
    }
}

/// One admin session's message on the hub's loop (#1079 L4): answered in the hub's own step, never waited on; an
/// action whose line went to the writer thread is answered later (`waiting`, through [`admin_written`]).
fn admin_event(
    hub: &mut Hub,
    live: &mut crate::admin::live::Live,
    a: AdminEv,
    t: u64,
    facts: &mut dyn FnMut() -> HealthFacts,
    keys: Option<&crate::admin::remote::AdminDoor>,
    waiting: &mut Option<tokio::sync::oneshot::Sender<ob_net_proto::admin::AdminDown>>,
) {
    use ob_net_proto::admin::{Act, Actor, AdminDown, AdminRefusal, Role};
    match a {
        AdminEv::Info { reply } => {
            let _ = reply.send(hub.admin_welcome(Role::Watch));
        }
        AdminEv::AuthFailed { key, note } => {
            hub.admin_key_line(Actor::Key { key, note }, Act::AuthFailed, &key, None, t);
        }
        AdminEv::Open { sid, caller, events, reply } => {
            hub.admin_session_line(&caller, Act::SessionOpen, None, t);
            let _ = reply.send(hub.admin_welcome(caller.role));
            live.open(sid, caller, events);
        }
        AdminEv::Request { sid, req, reply } => {
            let Some(caller) = live.get(sid).map(|s| s.caller.clone()) else {
                let _ = reply.send(AdminDown::Refused { id: None, why: AdminRefusal::OutOfOrder });
                return;
            };
            let mut answer = match hub.admin_begin(&caller, req, t) {
                crate::admin::AdminStep::Answer(a) => a,
                crate::admin::AdminStep::Writing => {
                    // Answered when the writer gives the line back (`admin_written`).
                    *waiting = Some(reply);
                    return;
                }
            };
            match &mut answer {
                AdminDown::Subscribed { topics, .. } => live.subscribe(sid, *topics),
                AdminDown::Status { health, .. } => {
                    fill_health(health, &facts());
                    if let Some(d) = keys {
                        d.fill_health(health);
                    }
                }
                // The keys are the key way's (the hub answers none): the owner reads those in force.
                AdminDown::Keys { rows, .. } => *rows = keys.map(|d| d.key_rows()).unwrap_or_default(),
                _ => {}
            }
            let _ = reply.send(answer);
        }
        AdminEv::Close { sid, reads } => {
            if let Some(s) = live.close(sid) {
                hub.admin_session_line(&s.caller, Act::SessionClose, Some(format!("{reads} reads")), t);
            }
        }
    }
}

/// A writer result on the hub's loop: an action's answer goes to the admin who waits for it.
fn admin_written(
    hub: &mut Hub,
    w: crate::admin::writer::Written,
    waiting: &mut Option<tokio::sync::oneshot::Sender<ob_net_proto::admin::AdminDown>>,
) {
    if let Some(answer) = hub.admin_written(w) {
        if let Some(reply) = waiting.take() {
            let _ = reply.send(answer);
        }
    }
}

/// The health numbers the hub does not know: the server's (uptime, traffic, the tick's timing, queues, memory).
#[derive(Clone, Debug, Default)]
struct HealthFacts {
    uptime_s: u64,
    bytes_in_per_s: u64,
    bytes_out_per_s: u64,
    kicks_total: u64,
    tick_us_p50: u32,
    tick_us_p99: u32,
    event_queue: u32,
    rss_mib: u32,
    rendezvous: Option<Rendezvous>,
    report_sink: Option<ob_net_proto::admin::ReportSink>,
    warnings: Vec<HealthWarning>,
}

/// The hub tick's budget (its interval); a p99 over it is `TickOverBudget`.
const TICK_BUDGET_US: u32 = 50_000;

fn fill_health(h: &mut Health, f: &HealthFacts) {
    h.uptime_s = f.uptime_s;
    h.bytes_in_per_s = f.bytes_in_per_s;
    h.bytes_out_per_s = f.bytes_out_per_s;
    h.kicks_total = f.kicks_total;
    h.hub_tick_us_p50 = f.tick_us_p50;
    h.hub_tick_us_p99 = f.tick_us_p99;
    h.event_queue = f.event_queue;
    h.rss_mib = f.rss_mib;
    if let Some(r) = f.rendezvous {
        h.rendezvous = r;
    }
    h.report_sink = f.report_sink.clone();
    h.warnings.extend(f.warnings.iter().copied());
    // Fixed codes in their order, each once.
    h.warnings.sort_by_key(|w| *w as u8);
    h.warnings.dedup();
}

/// What the loop keeps for the health numbers: the last ticks' times and the traffic counters' last reading.
struct HealthSide {
    ticks: std::collections::VecDeque<u32>,
    traffic: Option<(Instant, u64, u64)>,
    rates: (u64, u64),
    report_dropped: (u64, Option<Instant>),
}

impl HealthSide {
    const TICKS: usize = 256;

    fn new() -> Self {
        HealthSide { ticks: std::collections::VecDeque::new(), traffic: None, rates: (0, 0), report_dropped: (0, None) }
    }

    fn tick_took(&mut self, d: Duration) {
        if self.ticks.len() == Self::TICKS {
            self.ticks.pop_front();
        }
        self.ticks.push_back(d.as_micros().min(u128::from(u32::MAX)) as u32);
    }

    fn percentile(&self, p: usize) -> u32 {
        let mut v: Vec<u32> = self.ticks.iter().copied().collect();
        if v.is_empty() {
            return 0;
        }
        v.sort_unstable();
        v[((v.len() - 1) * p / 100).min(v.len() - 1)]
    }

    fn facts(
        &mut self,
        stats: &LiveStats,
        ev: &mpsc::Sender<Ev>,
        rv: &Mutex<RvStatus>,
        reports: Option<&crate::report::ReportSink>,
        origin: Instant,
        ban_file_failing: bool,
    ) -> HealthFacts {
        let now = Instant::now();
        let (bin, bout) = (stats.bytes_in.load(Ordering::Relaxed), stats.bytes_out.load(Ordering::Relaxed));
        match self.traffic {
            Some((at, i, o)) if now.duration_since(at) >= Duration::from_millis(500) => {
                let secs = now.duration_since(at).as_secs_f64();
                self.rates = ((bin.saturating_sub(i) as f64 / secs) as u64, (bout.saturating_sub(o) as f64 / secs) as u64);
                self.traffic = Some((now, bin, bout));
            }
            Some(_) => {}
            None => self.traffic = Some((now, bin, bout)),
        }
        let queue = (ev.max_capacity() - ev.capacity()) as u32;
        let (p50, p99) = (self.percentile(50), self.percentile(99));
        let mut warnings = Vec::new();
        if p99 > TICK_BUDGET_US {
            warnings.push(HealthWarning::TickOverBudget);
        }
        if queue as usize * 4 >= ev.max_capacity() * 3 {
            warnings.push(HealthWarning::QueueNearFull);
        }
        if ban_file_failing {
            warnings.push(HealthWarning::BanFileUnreadable);
        }
        let sink = reports.map(|r| {
            let (written, dropped) = r.counts();
            if dropped > self.report_dropped.0 {
                self.report_dropped = (dropped, Some(now));
            }
            ob_net_proto::admin::ReportSink { written, dropped }
        });
        // A report dropped in the last minute.
        if self.report_dropped.1.is_some_and(|t| now.duration_since(t) < Duration::from_secs(60)) {
            warnings.push(HealthWarning::ReportSinkDropping);
        }
        let rendezvous = match &*rv.lock().unwrap_or_else(|e| e.into_inner()) {
            RvStatus::Off => Rendezvous::Off,
            RvStatus::Registered { .. } => Rendezvous::Up,
            RvStatus::Connecting | RvStatus::Failed(_) => Rendezvous::Failing,
        };
        HealthFacts {
            uptime_s: origin.elapsed().as_secs(),
            bytes_in_per_s: self.rates.0,
            bytes_out_per_s: self.rates.1,
            kicks_total: stats.kicks.load(Ordering::Relaxed) as u64,
            tick_us_p50: p50,
            tick_us_p99: p99,
            event_queue: queue,
            rss_mib: rss_mib(),
            rendezvous: Some(rendezvous),
            report_sink: sink,
            warnings,
        }
    }
}

/// The server's resident memory, MiB (0 where the system does not say).
fn rss_mib() -> u32 {
    #[cfg(target_os = "linux")]
    {
        // The second field of statm: resident pages.
        let pages = std::fs::read_to_string("/proc/self/statm")
            .ok()
            .and_then(|t| t.split_whitespace().nth(1).and_then(|p| p.parse::<u64>().ok()))
            .unwrap_or(0);
        // SAFETY: sysconf has no preconditions.
        let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(4096) as u64;
        (pages * page / (1024 * 1024)).min(u64::from(u32::MAX)) as u32
    }
    #[cfg(not(target_os = "linux"))]
    {
        0
    }
}

/// Sends the outbox's datagrams.
fn send_batches(outs: &HashMap<ConnId, mpsc::Sender<ConnOut>>, stats: &LiveStats, batches: Vec<(ConnId, Vec<u8>)>) {
    for (cid, b) in batches {
        if let Some(tx) = outs.get(&cid) {
            stats.bytes_out.fetch_add(b.len() as u64, Ordering::Relaxed);
            let _ = tx.try_send(ConnOut::Datagram(b)); // datagrams may be lost
        }
    }
}

fn dispatch(
    hub: &mut Hub,
    outs: &mut HashMap<ConnId, mpsc::Sender<ConnOut>>,
    stats: &LiveStats,
    reports: Option<&crate::report::ReportSink>,
    outbox: &mut PoseOutbox,
    more: bool,
    now_us: u64,
) {
    let mut ready: Vec<(ConnId, Vec<u8>)> = Vec::new();
    for r in hub.take_reports() {
        if let Some(sink) = reports {
            sink.push(r);
        }
    }
    // Relayed poses leave as each receiver takes them: compact and together, or full.
    for r in hub.take_relays() {
        outbox.push(&r, now_us, &mut ready);
    }
    for o in hub.drain() {
        match o {
            Out::Control(cid, m) => {
                if matches!(m, ServerMsg::Kicked(_)) {
                    stats.kicks.fetch_add(1, Ordering::Relaxed);
                }
                if let (Some(tx), Ok(f)) = (outs.get(&cid), encode_control(&m)) {
                    stats.bytes_out.fetch_add(f.len() as u64, Ordering::Relaxed);
                    // A client that does not drain its control stream is dropped rather than buffered for.
                    match tx.try_send(ConnOut::Frame(f)) {
                        Ok(()) => {}
                        Err(mpsc::error::TrySendError::Full(_)) => {
                            log::warn!("connection {cid} dropped: it does not take its control messages");
                            outs.remove(&cid);
                        }
                        // Already closing (its writer has ended): nothing to say.
                        Err(mpsc::error::TrySendError::Closed(_)) => {
                            outs.remove(&cid);
                        }
                    }
                }
            }
            Out::Datagram(cid, d) => {
                if let (Some(tx), Ok(b)) = (outs.get(&cid), encode_datagram(&d)) {
                    stats.bytes_out.fetch_add(b.len() as u64, Ordering::Relaxed);
                    let _ = tx.try_send(ConnOut::Datagram(b)); // datagrams may be lost
                }
            }
            Out::Close(cid) => {
                outbox.forget(cid);
                if let Some(tx) = outs.remove(&cid) {
                    let _ = tx.try_send(ConnOut::Close);
                }
            }
        }
    }
    // With more messages queued, their poses may share these datagrams.
    if more { outbox.flush_overdue(now_us, &mut ready) } else { outbox.flush_due(now_us, &mut ready) }
    send_batches(outs, stats, ready);
    stats.players.store(hub.player_count(), Ordering::Relaxed);
    stats.query_players.store(hub.player_count().min(u16::MAX as usize) as u16, Ordering::Relaxed);
    stats.rooms.store(hub.room_count(), Ordering::Relaxed);
    stats.conns.store(hub.conn_count(), Ordering::Relaxed);
}

/// How long a joiner gets: each step of the join (handshake, code proof, control stream) has `step` plus 8 round trips
/// of the link, measured on the connection; a step that completes starts the next one afresh, but all of them together
/// are held to `cap`.
#[derive(Clone, Copy)]
struct JoinBudget {
    step: Duration,
    cap: Duration,
    /// [`ServerConfig::close_wait_us`].
    close_wait: Duration,
    /// [`ServerConfig::close_linger_us`].
    close_linger: Duration,
}

impl JoinBudget {
    /// The QUIC handshake: the link is not measured yet, so three steps' worth (a handshake over a lossy link is the
    /// slowest part of a join, and a stalled one costs one slot of the address's few).
    fn handshake(&self) -> Duration {
        (self.step * 3).min(self.cap)
    }

    /// The next step of a join that began at `start`, on `conn`.
    fn step(&self, conn: &quinn::Connection, start: Instant) -> Duration {
        let rtt = conn.rtt().min(self.cap / 8);
        (self.step + rtt * 8).min(self.cap.saturating_sub(start.elapsed()))
    }
}

/// One connection: handshake, the control stream, then reading until it ends.
async fn connection(
    incoming: quinn::Incoming,
    cid: ConnId,
    ev: mpsc::Sender<Ev>,
    budget: JoinBudget,
    auth: Arc<Auth>,
    door: Option<crate::verified::VerifiedDoor>,
    admin: Option<(crate::admin::remote::AdminDoor, Arc<quinn::ServerConfig>, mpsc::Sender<AdminEv>)>,
) {
    let start = Instant::now();
    let ip = incoming.remote_address().ip();
    // The key way (#1079 L6): only an address that may reach it now is offered the admin ALPN; every other handshake
    // gets the endpoint's own settings, exactly as without it.
    let (connecting, admin) = match admin {
        Some((d, cfg, tx)) => (incoming.accept_with(cfg), Some((d, tx))),
        None => (incoming.accept(), None),
    };
    let Ok(connecting) = connecting else { return };
    let Ok(Ok(conn)) = tokio::time::timeout(budget.handshake(), connecting).await else { return };
    let rtt = conn.rtt();
    // Which kind of code the joiner has: a short code's joiner proves the secret first; a long code's has pinned the
    // certificate already.
    let alpn = ob_net::chosen_alpn(&conn);
    // Verified play on this socket (#991): the handshake chose its ALPN, which the endpoint offers only with a door.
    // It never reaches the room: verified play's own limits admit it (or it is closed), and only then is the
    // handshake given back to this address's budget here, so its handshakes stay held to the two services' limits,
    // as on two servers. Its slot here is given back when this returns.
    // A remote operator (the admin ALPN, offered above only when on): its own sign-in and session; never the room's.
    // Its handshake stays counted against this address, and its slot here is held while the session lasts.
    if alpn.as_deref() == Some(ob_net_proto::admin::ADMIN_ALPN) {
        match admin {
            Some((d, tx)) => d.serve(conn, ip, tx).await,
            None => conn.close(1u32.into(), b"not offered"),
        }
        return;
    }
    if alpn.as_deref() == Some(ob_net_proto::verified::VERIFIED_ALPN) {
        match door {
            Some(d) if d.admit(ip) => {
                auth.guard.refund_handshake(ip);
                d.hand(conn, ip);
            }
            _ => conn.close(1u32.into(), b"busy"),
        }
        return;
    }
    // Nothing of the room reaches the connection, and nothing it sends is read, before this decision: the control
    // stream is accepted and the hub told only after it.
    let resume_only = if alpn.as_deref() == Some(ob_net::PAKE_ALPN) {
        // Each message of the proof has a step's time; the whole proof has two steps' and the cap's remainder.
        let step = budget.step(&conn, start);
        let proof = ob_net::pake::authenticate_host(&conn, &auth.guard, &auth.cert_hash, step);
        let whole = (step * 2).min(budget.cap.saturating_sub(start.elapsed()));
        let proof = match tokio::time::timeout(whole, proof).await {
            Ok(r) => r,
            Err(_) => Err(ob_net::AuthFailure::Protocol),
        };
        if let Err(why) = proof {
            log::info!("a joiner was not accepted: {why:?}");
            conn.close(3u32.into(), b"not accepted");
            return;
        }
        false
    } else {
        !auth.accept_long_codes
    };
    let Ok(Ok((send, mut recv))) = tokio::time::timeout(budget.step(&conn, start), conn.accept_bi()).await else {
        conn.close(1u32.into(), b"no control stream");
        return;
    };
    let (out_tx, out_rx) = mpsc::channel::<ConnOut>(256);
    // The chat key's binding: only the two ends of this connection can compute it.
    let binding = ob_net::player_key::room_binding(&conn);
    let _rtt = auth.rtts.hold(cid, &conn);
    if ev.send(Ev::Connect(cid, out_tx, resume_only, rtt.as_micros() as u64, binding, ip)).await.is_err() {
        return;
    }
    let writer = tokio::spawn(write_loop(conn.clone(), send, out_rx, budget.close_wait, budget.close_linger));
    let mut frames = FrameReader::new();
    let mut buf = vec![0u8; 4096];
    'main: loop {
        tokio::select! {
            r = recv.read(&mut buf) => match r {
                Ok(Some(n)) => {
                    frames.push(&buf[..n]);
                    loop {
                        match frames.next_frame() {
                            Ok(Some(p)) => {
                                let e = match decode_control::<ClientMsg>(&p) {
                                    Ok(m) => Ev::Control(cid, m, p.len()),
                                    Err(_) => Ev::Malformed(cid, false),
                                };
                                if ev.send(e).await.is_err() { break 'main; }
                            }
                            Ok(None) => break,
                            Err(_) => {
                                let _ = ev.send(Ev::Malformed(cid, true)).await;
                                break 'main;
                            }
                        }
                    }
                }
                _ => break 'main,
            },
            d = conn.read_datagram() => match d {
                Ok(b) => {
                    let e = match decode_datagram::<DatagramUp>(&b) {
                        Ok(m) => Ev::Datagram(cid, m, b.len()),
                        Err(_) => Ev::Malformed(cid, false),
                    };
                    if ev.send(e).await.is_err() { break 'main; }
                }
                Err(_) => break 'main,
            },
        }
    }
    let _ = ev.send(Ev::Disconnect(cid)).await;
    // Let the writer flush what the hub queued last (a kick notice), then close.
    let _ = tokio::time::timeout(budget.close_wait + budget.close_linger + Duration::from_millis(200), writer).await;
    conn.close(0u32.into(), b"");
}

async fn write_loop(conn: quinn::Connection, mut send: quinn::SendStream, mut rx: mpsc::Receiver<ConnOut>, close_wait: Duration, close_linger: Duration) {
    while let Some(o) = rx.recv().await {
        match o {
            ConnOut::Frame(f) => {
                if send.write_all(&f).await.is_err() {
                    break;
                }
            }
            ConnOut::Datagram(b) => {
                let _ = conn.send_datagram(b.into());
            }
            ConnOut::Close => {
                let _ = send.finish();
                let _ = tokio::time::timeout(close_wait, send.stopped()).await;
                if !close_linger.is_zero() {
                    // Cut short when the connection ends otherwise (the client closed it, the server's stop closed the
                    // endpoint): the linger never holds a stop.
                    tokio::select! {
                        _ = tokio::time::sleep(close_linger) => {}
                        _ = conn.closed() => {}
                    }
                }
                conn.close(2u32.into(), b"closed by the server");
                break;
            }
        }
    }
}
