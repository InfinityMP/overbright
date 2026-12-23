//! Overbright's online transport: QUIC through quinn.
//!
//! One connection per client: a reliable stream for control messages ([`ob_net_proto`] frames) and datagrams for
//! poses and clock sync. The server has a self-signed certificate; the client pins its fingerprint, which travels in
//! the long join code ([`JoinCode`]); a short code instead proves the host by a shared secret ([`pake`]). No
//! certificate authority is involved.
//!
//! - [`ServerIdentity`]: the key and certificate (made fresh, or kept in a file for a stable join code);
//! - [`JoinCode`]: server address plus secret (or, from 0.10.0, fingerprint), as short text; [`JoinTarget`] also reads a
//!   room code ([`RoomCode`]: room part plus secret), whose host [`discovery`] finds on the local network;
//! - [`Client`]: what the game calls (its own thread, no async in the game): connect, send, poll events, read the
//!   server clock and the connection stats;
//! - [`listen`]: the server's endpoint (used by `ob-server`);
//! - [`rendezvous`]: the meeting server's protocol: a host registers its room part, a joiner looks it up;
//! - [`punch`]: hole punching on the game's own socket, and [`connect_room`]: a room code through a meeting server
//!   (direct, then punched, then relayed);
//! - [`relay`]: the relay's protocol and the socket layers on both sides (channels to synthetic addresses);
//! - [`link`]: a seeded lossy link (latency, jitter, loss, reordering) in the socket layer, for tests;
//! - [`clock`]: the clock offset estimate;
//! - [`player_key`] and [`verified`]: the player's per-server key and the verified-play sign-in and run submission.
//!
//! Nothing here opens a socket until [`Client::connect`] or [`listen`] is called.

pub mod chat_filter;
pub mod chat_log;
pub mod client;
pub mod clock;
pub mod code;
pub mod identity;
pub mod discovery;
pub mod link;
pub mod pake;
pub mod privacy;
pub mod player_key;
pub mod punch;
pub mod query;
pub mod relay;
pub mod rendezvous;
pub mod server_choice;
pub mod session;
pub mod portmap;
pub mod status;
pub mod verified;
pub mod address;
pub mod admin_remote;
mod plain_socket;
pub mod stats;
mod tls;

pub use client::{Client, ClientEvent, ClientOptions, GameAsk, HandoverState, JoinRequest, Meet, WorldJoin};
pub use address::{AddrError, meeting_server_full, meeting_server_problem, display_server_addr, parse_server_addr};
pub use code::{Auth, DEFAULT_PORT, JoinCode, JoinTarget};
pub use pake::{AttemptGuard, AuthFailure, CodeStatus, Limits, PAKE_ALPN, ROOM_BITS, RoomCode, RoomId, SECRET_BITS, Secret};
pub use identity::ServerIdentity;
pub use link::LinkProfile;
pub use punch::{PathKind, PunchHandle};
pub use relay::{RelayHandle, RelayVia};
pub use stats::NetStats;
pub use status::{ConnStatus, Phase, Route};
pub use tls::{FINGERPRINT_LEN, fingerprint_of, grouped_hex};

pub use quinn;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

static ATTEMPTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// How many times this process tried to open a socket through this crate ([`listen`], [`connect_raw`],
/// [`Client::connect`]). Zero unless something asked for online play: the tests that check Online-off makes no
/// network attempt read it.
pub fn network_attempts() -> u64 {
    ATTEMPTS.load(std::sync::atomic::Ordering::Relaxed)
}

thread_local! {
    static ATTEMPTS_HERE: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Like [`network_attempts`], but only the attempts made on the calling thread. Every entry point counted here is
/// called synchronously on the caller's thread, so a test that drives one game instance on its own thread reads
/// exactly that instance's attempts, however many other tests run beside it in the same process.
pub fn network_attempts_here() -> u64 {
    ATTEMPTS_HERE.with(|c| c.get())
}

pub(crate) fn note_attempt() {
    ATTEMPTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    ATTEMPTS_HERE.with(|c| c.set(c.get() + 1));
}

/// How long a client lets each wait of a connection take while it keeps making progress (the server's whole-join cap, `ob-server`'s `join_cap_us`).
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// A connection that heard nothing for this long is closed (keep-alives go at a third of it).
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(6);

/// The socket buffers a server asks for (bytes, each way; #793). One server socket takes every player's poses and
/// acknowledgements: 256 players in a world are about 40 000 datagrams a second in, and the system's usual 208 KB
/// receive buffer overflowed (seen as drops on the server's socket in the 300-player measure). The system may give
/// less (Linux caps it at `net.core.rmem_max`/`wmem_max`); the server logs what it got.
pub const SERVER_SOCKET_BUFFER: usize = 4 << 20;

/// A server's UDP socket on `addr` with [`SERVER_SOCKET_BUFFER`] asked for (best effort: a stack that refuses keeps
/// its own sizes).
fn server_socket(addr: SocketAddr) -> std::io::Result<std::net::UdpSocket> {
    let socket = std::net::UdpSocket::bind(addr)?;
    match quinn::udp::UdpSocketState::new((&socket).into()) {
        Ok(state) => {
            let _ = state.set_recv_buffer_size((&socket).into(), SERVER_SOCKET_BUFFER);
            let _ = state.set_send_buffer_size((&socket).into(), SERVER_SOCKET_BUFFER);
            let (rx, tx) = (state.recv_buffer_size((&socket).into()), state.send_buffer_size((&socket).into()));
            log::info!("online: server socket buffers {} KB in, {} KB out", rx.unwrap_or(0) >> 10, tx.unwrap_or(0) >> 10);
        }
        Err(e) => log::info!("online: server socket buffers left as the system has them ({e})"),
    }
    Ok(socket)
}

/// Why a transport call failed.
#[derive(Debug)]
pub enum NetError {
    Io(std::io::Error),
    Tls(String),
    Connect(String),
    /// The server showed another certificate than the pinned one (the operator key way); the words name both.
    WrongPin(String),
    Code(code::CodeError),
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::Io(e) => write!(f, "network error: {e}"),
            NetError::Tls(e) => write!(f, "certificate error: {e}"),
            NetError::Connect(e) => write!(f, "could not connect: {e}"),
            NetError::WrongPin(e) => write!(f, "{e}"),
            NetError::Code(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for NetError {}

impl From<std::io::Error> for NetError {
    fn from(e: std::io::Error) -> Self {
        NetError::Io(e)
    }
}

/// The QUIC idle time every connection of this process gets, in milliseconds (0: [`IDLE_TIMEOUT`]). Only tests that run
/// a client and a server in one process set it ([`set_test_idle`]).
static TEST_IDLE_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Tests only: give every connection and endpoint this process makes from now on `idle` as its QUIC idle time (`None`:
/// back to [`IDLE_TIMEOUT`]). A test with both ends of a connection in one process stops both when the machine does not
/// run the process for a few seconds (a loaded gate), which a lost peer cannot be told from; this keeps its connections
/// alive through that. The game and the server never call it.
pub fn set_test_idle(idle: Option<Duration>) {
    TEST_IDLE_MS.store(idle.map_or(0, |d| d.as_millis() as u64), std::sync::atomic::Ordering::Relaxed);
}

/// The QUIC idle time new connections get: [`IDLE_TIMEOUT`] unless a test asked for more ([`set_test_idle`]).
pub(crate) fn idle_now() -> Duration {
    match TEST_IDLE_MS.load(std::sync::atomic::Ordering::Relaxed) {
        0 => IDLE_TIMEOUT,
        ms => Duration::from_millis(ms),
    }
}

pub(crate) fn transport_config() -> quinn::TransportConfig {
    transport_config_idle(idle_now())
}

/// [`transport_config`] with the silence a connection lives through set to `idle` ([`IDLE_TIMEOUT`] everywhere but in
/// tests that run a client and a server in one process on a machine that may not run it for a while).
pub(crate) fn transport_config_idle(idle: Duration) -> quinn::TransportConfig {
    let mut t = quinn::TransportConfig::default();
    t.keep_alive_interval(Some(idle / 3));
    t.max_idle_timeout(Some(quinn::IdleTimeout::try_from(idle).expect("idle timeout fits")));
    // The first stream proves a short code's secret, the second carries the control messages.
    t.max_concurrent_bidi_streams(2u8.into());
    t.max_concurrent_uni_streams(0u8.into());
    t.datagram_receive_buffer_size(Some(64 * 1024));
    t.datagram_send_buffer_size(64 * 1024);
    t
}

/// Opens the server's endpoint on `addr` (port 0: any free port). With `link` the socket delays and drops packets
/// as the profile says (tests). Call it inside a tokio runtime.
pub fn listen(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
) -> Result<quinn::Endpoint, NetError> {
    listen_as(addr, identity, link, false)
}

/// [`listen`] for a meeting server (`rendezvous`: it answers [`rendezvous::RV_ALPN`] and nothing else).
pub fn listen_as(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    rendezvous: bool,
) -> Result<quinn::Endpoint, NetError> {
    listen_as_q(addr, identity, link, rendezvous, None)
}

/// [`listen`] for a game's server that also answers the server-info query ([`query`]) with `query`.
pub fn listen_queryable(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    query: Option<query::QueryHook>,
) -> Result<quinn::Endpoint, NetError> {
    listen_as_q(addr, identity, link, false, query)
}

fn listen_as_q(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    rendezvous: bool,
    query: Option<query::QueryHook>,
) -> Result<quinn::Endpoint, NetError> {
    note_attempt();
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let socket = server_socket(addr)?;
    let socket = link::wrap_socket(socket, link, &*runtime)?;
    let socket = match query {
        Some(hook) if !rendezvous => query::QuerySocket::new(socket, hook),
        _ => socket,
    };
    endpoint_on(socket, identity, if rendezvous { tls::Service::Meeting } else { tls::Service::Game })
}

/// [`listen`] for a verified-play server (it answers [`ob_net_proto::verified::VERIFIED_ALPN`] and nothing else).
pub fn listen_verified(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
) -> Result<quinn::Endpoint, NetError> {
    note_attempt();
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let socket = server_socket(addr)?;
    let socket = link::wrap_socket(socket, link, &*runtime)?;
    endpoint_on(socket, identity, tls::Service::Verified)
}

/// [`listen_verified`] with the QUIC idle time of its connections set to `idle` (the connection's other end must allow
/// it too: the shorter of the two counts).
pub fn listen_verified_idle(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    idle: Duration,
) -> Result<quinn::Endpoint, NetError> {
    note_attempt();
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let socket = server_socket(addr)?;
    let socket = link::wrap_socket(socket, link, &*runtime)?;
    endpoint_on_idle(socket, identity, tls::Service::Verified, idle)
}

/// A meeting server that is also a relay: relay messages on its port go to `service`, QUIC to the endpoint.
pub fn listen_relay_server(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    service: Arc<dyn relay::RelayService>,
) -> Result<quinn::Endpoint, NetError> {
    note_attempt();
    let socket = link::wrap_socket_plain(server_socket(addr)?, link)?;
    endpoint_on(relay::DemuxSocket::new(socket, service), identity, tls::Service::Meeting)
}

/// [`listen`] for a game's server that relayed joiners may reach through the relay at `relay`: the same socket also
/// serves direct connections. The handle tells the relay which room this host is ([`RelayHandle::host_hello`]).
pub fn listen_relayed(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    relay: SocketAddr,
) -> Result<(quinn::Endpoint, RelayHandle), NetError> {
    listen_relayed_q(addr, identity, link, relay, None)
}

/// [`listen_relayed`] that also answers the server-info query.
pub fn listen_relayed_q(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    relay: SocketAddr,
    query: Option<query::QueryHook>,
) -> Result<(quinn::Endpoint, RelayHandle), NetError> {
    note_attempt();
    let socket = link::wrap_socket_plain(server_socket(addr)?, link)?;
    let socket = match query {
        Some(hook) => query::QuerySocket::new(socket, hook),
        None => socket,
    };
    let (socket, handle) = relay::RelaySocket::new(socket, relay, false)?;
    Ok((endpoint_on(socket, identity, tls::Service::Game)?, handle))
}

/// [`listen`] for a host that registers with a meeting server: the listening socket punches when the meeting server
/// says a joiner wants in ([`punch`], filtered before QUIC), and with `relay` it also serves joiners through that relay
/// ([`listen_relayed`]). One socket for all of it, so the router's mapping the meeting server saw is the one every
/// path uses.
pub fn listen_meeting(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    relay: Option<SocketAddr>,
) -> Result<(quinn::Endpoint, PunchHandle, Option<RelayHandle>), NetError> {
    listen_meeting_q(addr, identity, link, relay, None)
}

/// [`listen_meeting`] that also answers the server-info query.
pub fn listen_meeting_q(
    addr: SocketAddr,
    identity: &ServerIdentity,
    link: Option<LinkProfile>,
    relay: Option<SocketAddr>,
    query: Option<query::QueryHook>,
) -> Result<(quinn::Endpoint, PunchHandle, Option<RelayHandle>), NetError> {
    note_attempt();
    let socket = link::wrap_socket_plain(server_socket(addr)?, link)?;
    let (socket, punch) = punch::PunchSocket::new(socket)?;
    let socket = match query {
        Some(hook) => query::QuerySocket::new(socket, hook),
        None => socket,
    };
    let (socket, relay) = match relay {
        Some(r) => {
            let (s, h) = relay::RelaySocket::new(socket, r, false)?;
            (s, Some(h))
        }
        None => (socket, None),
    };
    Ok((endpoint_on(socket, identity, tls::Service::Game)?, punch, relay))
}

/// Makes a game's server endpoint (any of the `listen*` above but the meeting server's) also answer verified play
/// on the same socket (#991): a connection whose handshake picked [`ob_net_proto::verified::VERIFIED_ALPN`] is a
/// verified-play session, every other one is the game's as before. `identity` must be the one the endpoint was made
/// with. Connections already open are not touched. The idle time stays the endpoint's own ([`idle_now`]: a test
/// process's patience is not dropped back to [`IDLE_TIMEOUT`] here).
pub fn answer_verified_too(ep: &quinn::Endpoint, identity: &ServerIdentity) -> Result<(), NetError> {
    ep.set_server_config(Some(server_config(identity, tls::Service::GameWith { verified: true, admin: false }, idle_now())?));
    Ok(())
}

/// Tests only: gives the connections `ep` (a plain game server's endpoint) accepts from now on `idle` as their QUIC idle
/// time, whatever the process's own is ([`set_test_idle`]). QUIC takes the shorter of the two ends' times, so a test of a
/// lost or stalled peer gets the product's [`IDLE_TIMEOUT`] for its own server and leaves every other test's
/// connections their patience.
pub fn set_endpoint_idle(ep: &quinn::Endpoint, identity: &ServerIdentity, idle: Duration) -> Result<(), NetError> {
    ep.set_server_config(Some(server_config(identity, tls::Service::Game, idle)?));
    Ok(())
}

/// The server settings of a game's server endpoint that answers verified play (`verified`, as
/// [`answer_verified_too`]) and the admin protocol's key way (`admin`, #1079,
/// [`ob_net_proto::admin::ADMIN_ALPN`]) besides the game's own ALPNs. The server hands it to the connections it lets
/// reach the admin ALPN (`quinn::Incoming::accept_with`); every other connection keeps the endpoint's own settings,
/// which never name the admin ALPN, so a scanner (or an address the operator did not allow) never sees it.
pub fn game_server_config(identity: &ServerIdentity, verified: bool, admin: bool) -> Result<Arc<quinn::ServerConfig>, NetError> {
    Ok(Arc::new(server_config(identity, tls::Service::GameWith { verified, admin }, idle_now())?))
}

/// The ALPN name a server connection's handshake chose (None: none, or not a rustls connection).
pub fn chosen_alpn(conn: &quinn::Connection) -> Option<Vec<u8>> {
    conn.handshake_data()
        .and_then(|d| d.downcast::<quinn::crypto::rustls::HandshakeData>().ok())
        .and_then(|d| d.protocol.clone())
}

fn server_config(identity: &ServerIdentity, service: tls::Service, idle: Duration) -> Result<quinn::ServerConfig, NetError> {
    let crypto = tls::server_crypto(identity, service)?;
    let mut cfg = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    cfg.transport_config(Arc::new(transport_config_idle(idle)));
    cfg.migration(false);
    Ok(cfg)
}

fn endpoint_on(
    socket: Arc<dyn quinn::AsyncUdpSocket>,
    identity: &ServerIdentity,
    service: tls::Service,
) -> Result<quinn::Endpoint, NetError> {
    endpoint_on_idle(socket, identity, service, idle_now())
}

fn endpoint_on_idle(
    socket: Arc<dyn quinn::AsyncUdpSocket>,
    identity: &ServerIdentity,
    service: tls::Service,
    idle: Duration,
) -> Result<quinn::Endpoint, NetError> {
    let cfg = server_config(identity, service, idle)?;
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    Ok(quinn::Endpoint::new_with_abstract_socket(relay::endpoint_config(), Some(cfg), socket, runtime)?)
}

/// Opens a QUIC connection to the server in `code`, accepting only its pinned certificate. [`Client`] uses it; tools
/// and tests that speak the protocol themselves can too. Call it inside a tokio runtime.
pub async fn connect_raw(
    code: &JoinCode,
    link: Option<LinkProfile>,
    timeout: Duration,
) -> Result<(quinn::Endpoint, quinn::Connection), NetError> {
    connect_raw_via(code, None, link, timeout).await
}

/// [`connect_raw`] through a relay when `via` is given: the joiner opens a channel to the room's host at the relay
/// (which must have been looked up from this address first) and talks to it as to a server at `code.addr`'s place; the
/// code's fingerprint or secret is checked as ever, so the relay sees only what QUIC encrypts.
pub async fn connect_raw_via(
    code: &JoinCode,
    via: Option<RelayVia>,
    link: Option<LinkProfile>,
    timeout: Duration,
) -> Result<(quinn::Endpoint, quinn::Connection), NetError> {
    note_attempt();
    let cfg = tls::client_config(match code.auth {
        Auth::Fingerprint(f) => Some(f),
        Auth::Secret(_) => None,
    })?;
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let family = via.map_or(code.addr, |v| v.relay);
    let bind: SocketAddr = if family.is_ipv6() { "[::]:0".parse().unwrap() } else { "0.0.0.0:0".parse().unwrap() };
    let (socket, handle) = match via {
        None => (link::wrap_socket(std::net::UdpSocket::bind(bind)?, link, &*runtime)?, None),
        Some(v) => {
            let s = link::wrap_socket_plain(std::net::UdpSocket::bind(bind)?, link)?;
            let (s, h) = relay::RelaySocket::new(s, v.relay, true)?;
            (s, Some((h, v.room)))
        }
    };
    let mut endpoint =
        quinn::Endpoint::new_with_abstract_socket(relay::endpoint_config(), None, socket, runtime)?;
    endpoint.set_default_client_config(cfg);
    let target = match handle {
        None => code.addr,
        Some((h, room)) => h.open(room, timeout).await.map_err(|e| NetError::Connect(e.to_string()))?,
    };
    let conn = handshake(&endpoint, target, code.auth, timeout).await.map_err(|(e, _)| e)?;
    Ok((endpoint, conn))
}

/// The QUIC handshake to `target` on `endpoint` (its default client config pins or not, as `auth` needs), then the
/// secret's proof for a short code. The error's flag: the host was reached (QUIC came up) and turned the try down,
/// which no other path would change.
async fn handshake(
    endpoint: &quinn::Endpoint,
    target: SocketAddr,
    auth: Auth,
    timeout: Duration,
) -> Result<quinn::Connection, (NetError, bool)> {
    let connecting =
        endpoint.connect(target, tls::SERVER_NAME).map_err(|e| (NetError::Connect(e.to_string()), false))?;
    let conn = match tokio::time::timeout(timeout, connecting).await {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return Err((NetError::Connect(e.to_string()), false)),
        Err(_) => return Err((NetError::Connect("timed out".into()), false)),
    };
    if let Auth::Secret(secret) = auth {
        // A host that is not the one the code names, or a wrong secret, ends here: nothing is sent before it.
        if let Err(e) = pake::authenticate_joiner(&conn, secret, timeout).await {
            // Tell the host at once (its try ends now and counts) rather than leaving it to time out.
            conn.close(3u32.into(), b"not accepted");
            let _ = tokio::time::timeout(Duration::from_millis(300), endpoint.wait_idle()).await;
            return Err((e, true));
        }
    }
    Ok(conn)
}

/// The joiner's one socket for [`connect_room`]: punching innermost, then the relay layer for `rv`, then QUIC (a client
/// endpoint whose default config proves a secret, no pin). Call it inside a tokio runtime.
pub fn joiner_endpoint(
    rv: SocketAddr,
    link: Option<LinkProfile>,
) -> Result<(quinn::Endpoint, PunchHandle, RelayHandle), NetError> {
    note_attempt();
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let bind: SocketAddr = if rv.is_ipv6() { "[::]:0".parse().unwrap() } else { "0.0.0.0:0".parse().unwrap() };
    let socket = link::wrap_socket_plain(std::net::UdpSocket::bind(bind)?, link)?;
    let (socket, punch) = punch::PunchSocket::new(socket)?;
    let (socket, relay_h) = relay::RelaySocket::new(socket, rv, true)?;
    let mut endpoint = quinn::Endpoint::new_with_abstract_socket(relay::endpoint_config(), None, socket, runtime)?;
    endpoint.set_default_client_config(tls::client_config(None)?);
    Ok((endpoint, punch, relay_h))
}

/// How long [`connect_room`] tries each host address straight away before it asks for a punch.
pub const DIRECT_TRY: Duration = Duration::from_millis(1500);
/// How long it waits for the host's punch to come through.
pub const PUNCH_WAIT: Duration = Duration::from_secs(4);

/// A room code through the meeting server at `rv`, from one socket of the joiner's own (the meeting server, the
/// punches, the host and the relay all see the same router mapping):
///
/// 1. **Direct**: the meeting server names the host's addresses; each is tried for [`DIRECT_TRY`] (a host on the
///    internet, or behind a router that forwards its port).
/// 2. **Punched**: the meeting server tells the host this socket's address and hands both the same punch id; both
///    punch ([`punch`]), and the connection starts on the host address that answered within [`PUNCH_WAIT`].
/// 3. **Relayed** (`relay`): a channel to the host at the relay on the meeting server's port ([`relay`]).
///
/// The room's secret is proven over whichever path came up, so neither the meeting server nor the relay can pose as
/// the host. A host that fails the secret ends the try at once (a planted address), it is not retried elsewhere.
/// Returns the endpoint, the connection, the host's address as this socket sees it, and the path.
pub async fn connect_room(
    code: RoomCode,
    rv: SocketAddr,
    relay: bool,
    link: Option<LinkProfile>,
    timeout: Duration,
) -> Result<(quinn::Endpoint, quinn::Connection, SocketAddr, PathKind), NetError> {
    let (endpoint, punch, relay_h) = joiner_endpoint(rv, link)?;
    let auth = Auth::Secret(code.secret);
    let rv_err = |e: rendezvous::RvError| NetError::Connect(e.to_string());
    let found = rendezvous::meet(&endpoint, rv, code.room, false, timeout).await.map_err(rv_err)?;
    let Some((found, _)) = found else {
        return Err(NetError::Connect("the meeting server knows no such room (is the host still there?)".into()));
    };
    // 1. Direct.
    for &a in found.candidates.iter().filter(|a| a.is_ipv4() == rv.is_ipv4()) {
        match handshake(&endpoint, a, auth, DIRECT_TRY).await {
            Ok(c) => return Ok((endpoint, c, a, PathKind::Direct)),
            Err((e, true)) => return Err(e),
            Err((e, false)) => log::info!("online: {a} not reached directly ({e}); asking for a punch"),
        }
    }
    // 2. Punched.
    match rendezvous::meet(&endpoint, rv, code.room, true, timeout).await {
        Ok(Some((found, Some(id)))) => {
            let peers: Vec<SocketAddr> =
                found.candidates.iter().copied().filter(|a| a.is_ipv4() == rv.is_ipv4()).collect();
            punch.punch(id, peers);
            match punch.wait_answer(&id, PUNCH_WAIT).await {
                Some(a) => match handshake(&endpoint, a, auth, timeout).await {
                    Ok(c) => return Ok((endpoint, c, a, PathKind::Punched)),
                    Err((e, true)) => return Err(e),
                    Err((e, false)) => {
                        log::info!("online: the punch to {a} came through but the connection did not ({e})")
                    }
                },
                None => log::info!("online: no punch came through (a router that changes the port per destination?)"),
            }
        }
        Ok(_) => log::info!("online: the meeting server did not arrange a punch"),
        Err(e) => log::info!("online: {e}"),
    }
    // 3. Relayed.
    if !relay {
        return Err(NetError::Connect(
            "the host could not be reached directly or by punching, and no relay is set".into(),
        ));
    }
    let target = relay_h.open(code.room, timeout).await.map_err(|e| NetError::Connect(format!("relay: {e}")))?;
    let c = handshake(&endpoint, target, auth, timeout).await.map_err(|(e, _)| e)?;
    Ok((endpoint, c, target, PathKind::Relayed))
}

/// A UDP port that is free now, on all addresses (#719: the port a joiner would host on if the host left; it is bound
/// only for this call). Counted as a network attempt like every socket this crate opens. `None` when none could be bound.
pub fn reserve_port() -> Option<u16> {
    note_attempt();
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.local_addr().ok().map(|a| a.port())
}

/// This machine's address on the local network, as the operating system would route a packet to the internet from
/// (a UDP socket "connected" to a documentation address: nothing is sent). For a join code on a LAN; players across the
/// internet need the router's public address instead. `None` when the machine has no route.
pub fn local_address_guess() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// The digest of a resume token (#719): what the host's server hands the successor instead of the token, so the
/// successor can recognise a player coming back with its token, but cannot use the digest to take the player's slot
/// at the host that is leaving.
pub fn resume_digest(token: &[u8; 16]) -> [u8; 16] {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(b"overbright resume digest v1");
    h.update(token);
    let mut out = [0u8; 16];
    out.copy_from_slice(&h.finalize()[..16]);
    out
}
