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
//! - [`link`]: a seeded lossy link (latency, jitter, loss, reordering) in the socket layer, for tests;
//! - [`clock`]: the clock offset estimate.
//!
//! Nothing here opens a socket until [`Client::connect`] or [`listen`] is called.

pub mod client;
pub mod clock;
pub mod code;
pub mod identity;
pub mod discovery;
pub mod link;
pub mod pake;
pub mod portmap;
mod plain_socket;
pub mod stats;
mod tls;

pub use client::{Client, ClientEvent, ClientOptions, JoinRequest};
pub use code::{Auth, DEFAULT_PORT, JoinCode, JoinTarget};
pub use pake::{AttemptGuard, AuthFailure, CodeStatus, Limits, PAKE_ALPN, ROOM_BITS, RoomCode, RoomId, SECRET_BITS, Secret};
pub use identity::ServerIdentity;
pub use link::LinkProfile;
pub use stats::NetStats;
pub use tls::{FINGERPRINT_LEN, fingerprint_of};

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

pub(crate) fn note_attempt() {
    ATTEMPTS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A connection that heard nothing for this long is closed (keep-alives go at a third of it).
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(6);

/// Why a transport call failed.
#[derive(Debug)]
pub enum NetError {
    Io(std::io::Error),
    Tls(String),
    Connect(String),
    Code(code::CodeError),
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetError::Io(e) => write!(f, "network error: {e}"),
            NetError::Tls(e) => write!(f, "certificate error: {e}"),
            NetError::Connect(e) => write!(f, "could not connect: {e}"),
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

pub(crate) fn transport_config() -> quinn::TransportConfig {
    let mut t = quinn::TransportConfig::default();
    t.keep_alive_interval(Some(IDLE_TIMEOUT / 3));
    t.max_idle_timeout(Some(quinn::IdleTimeout::try_from(IDLE_TIMEOUT).expect("idle timeout fits")));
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
    note_attempt();
    let crypto = tls::server_crypto(identity)?;
    let mut cfg = quinn::ServerConfig::with_crypto(Arc::new(crypto));
    cfg.transport_config(Arc::new(transport_config()));
    cfg.migration(false);
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let socket = std::net::UdpSocket::bind(addr)?;
    let socket = link::wrap_socket(socket, link, &*runtime)?;
    Ok(quinn::Endpoint::new_with_abstract_socket(quinn::EndpointConfig::default(), Some(cfg), socket, runtime)?)
}

/// Opens a QUIC connection to the server in `code`, accepting only its pinned certificate. [`Client`] uses it; tools
/// and tests that speak the protocol themselves can too. Call it inside a tokio runtime.
pub async fn connect_raw(
    code: &JoinCode,
    link: Option<LinkProfile>,
    timeout: Duration,
) -> Result<(quinn::Endpoint, quinn::Connection), NetError> {
    note_attempt();
    let cfg = tls::client_config(match code.auth {
        Auth::Fingerprint(f) => Some(f),
        Auth::Secret(_) => None,
    })?;
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let bind: SocketAddr = if code.addr.is_ipv6() { "[::]:0".parse().unwrap() } else { "0.0.0.0:0".parse().unwrap() };
    let socket = link::wrap_socket(std::net::UdpSocket::bind(bind)?, link, &*runtime)?;
    let mut endpoint =
        quinn::Endpoint::new_with_abstract_socket(quinn::EndpointConfig::default(), None, socket, runtime)?;
    endpoint.set_default_client_config(cfg);
    let connecting = endpoint.connect(code.addr, tls::SERVER_NAME).map_err(|e| NetError::Connect(e.to_string()))?;
    let conn = match tokio::time::timeout(timeout, connecting).await {
        Ok(Ok(c)) => c,
        Ok(Err(e)) => return Err(NetError::Connect(e.to_string())),
        Err(_) => return Err(NetError::Connect("timed out".into())),
    };
    if let Auth::Secret(secret) = code.auth {
        // A host that is not the one the code names, or a wrong secret, ends here: nothing is sent before it.
        if let Err(e) = pake::authenticate_joiner(&conn, secret, timeout).await {
            // Tell the host at once (its try ends now and counts) rather than leaving it to time out.
            conn.close(3u32.into(), b"not accepted");
            let _ = tokio::time::timeout(Duration::from_millis(300), endpoint.wait_idle()).await;
            return Err(e);
        }
    }
    Ok((endpoint, conn))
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
