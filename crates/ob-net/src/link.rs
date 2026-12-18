//! A seeded lossy link in the socket layer, for tests: every packet an endpoint sends may be dropped, delayed by a
//! base latency plus jitter, or held back extra so it arrives after later ones (reordering). The whole QUIC stack
//! runs over it (retransmissions, congestion control), so a test sees what a bad connection does to the real code.
//! Loopback only, in one process. Not used unless an endpoint is given a [`LinkProfile`].

use quinn::{
    AsyncUdpSocket, Runtime, UdpPoller,
    udp::{RecvMeta, Transmit},
};
use std::fmt;
use std::io::{self, IoSliceMut};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

/// How the link behaves, one direction (each endpoint shapes what it sends).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LinkProfile {
    /// Seed of the random choices (the same seed and the same send order give the same drops and delays).
    pub seed: u64,
    pub latency_ms: f32,
    /// Each packet's delay varies by up to plus or minus this.
    pub jitter_ms: f32,
    /// Chance a packet is dropped, 0 to 1.
    pub loss: f32,
    /// Chance a packet is held back by `reorder_extra_ms` more.
    pub reorder: f32,
    pub reorder_extra_ms: f32,
    /// An outage: every packet sent from `outage_at_ms` after the socket was made, for `outage_ms`, is dropped (0: none).
    pub outage_at_ms: f32,
    pub outage_ms: f32,
}

impl LinkProfile {
    /// A perfect link.
    pub const fn perfect(seed: u64) -> Self {
        Self { seed, latency_ms: 0.0, jitter_ms: 0.0, loss: 0.0, reorder: 0.0, reorder_extra_ms: 0.0, outage_at_ms: 0.0, outage_ms: 0.0 }
    }
    /// A LAN.
    pub const fn lan(seed: u64) -> Self {
        Self { seed, latency_ms: 1.0, jitter_ms: 0.5, loss: 0.0, reorder: 0.0, reorder_extra_ms: 0.0, outage_at_ms: 0.0, outage_ms: 0.0 }
    }
    /// A good home connection to a near server.
    pub const fn broadband(seed: u64) -> Self {
        Self { seed, latency_ms: 25.0, jitter_ms: 5.0, loss: 0.005, reorder: 0.01, reorder_extra_ms: 15.0, outage_at_ms: 0.0, outage_ms: 0.0 }
    }
    /// A far server over wifi: 120 ms, jittery, 3 % loss, some reordering.
    pub const fn poor(seed: u64) -> Self {
        Self { seed, latency_ms: 60.0, jitter_ms: 30.0, loss: 0.03, reorder: 0.05, reorder_extra_ms: 40.0, outage_at_ms: 0.0, outage_ms: 0.0 }
    }
    /// Bad: 250 ms round trips, 8 % loss.
    pub const fn awful(seed: u64) -> Self {
        Self { seed, latency_ms: 125.0, jitter_ms: 50.0, loss: 0.08, reorder: 0.10, reorder_extra_ms: 80.0, outage_at_ms: 0.0, outage_ms: 0.0 }
    }

    /// The same link with an outage of `ms` starting `at_ms` after its socket was made.
    pub const fn with_outage(mut self, at_ms: f32, ms: f32) -> Self {
        self.outage_at_ms = at_ms;
        self.outage_ms = ms;
        self
    }

    pub(crate) fn is_perfect(&self) -> bool {
        self.latency_ms <= 0.0
            && self.jitter_ms <= 0.0
            && self.loss <= 0.0
            && self.reorder <= 0.0
            && self.outage_ms <= 0.0
    }
}

struct Rng(u64);
impl Rng {
    fn next_f32(&mut self) -> f32 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }
}

struct LossySocket {
    inner: Arc<dyn AsyncUdpSocket>,
    profile: LinkProfile,
    rng: Mutex<Rng>,
    made: std::time::Instant,
}

impl fmt::Debug for LossySocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "LossySocket({:?})", self.profile)
    }
}

impl AsyncUdpSocket for LossySocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        self.inner.clone().create_io_poller()
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        let (dropped, delay_ms) = {
            let mut r = self.rng.lock().unwrap_or_else(|e| e.into_inner());
            let p = &self.profile;
            let dropped = r.next_f32() < p.loss;
            let mut d = p.latency_ms + (r.next_f32() * 2.0 - 1.0) * p.jitter_ms;
            if r.next_f32() < p.reorder {
                d += p.reorder_extra_ms;
            }
            (dropped, d.max(0.0))
        };
        let since = self.made.elapsed().as_secs_f32() * 1000.0;
        let p = &self.profile;
        if dropped || (p.outage_ms > 0.0 && since >= p.outage_at_ms && since < p.outage_at_ms + p.outage_ms) {
            return Ok(());
        }
        if delay_ms < 0.05 {
            return self.inner.try_send(t);
        }
        let inner = self.inner.clone();
        let (dest, ecn, src, data) = (t.destination, t.ecn, t.src_ip, t.contents.to_vec());
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_secs_f32(delay_ms / 1000.0)).await;
            let _ =
                inner.try_send(&Transmit { destination: dest, ecn, contents: &data, segment_size: None, src_ip: src });
        });
        Ok(())
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        self.inner.poll_recv(cx, bufs, meta)
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    // One packet per transmit, so the link can drop and delay them one by one.
    fn max_transmit_segments(&self) -> usize {
        1
    }

    fn max_receive_segments(&self) -> usize {
        self.inner.max_receive_segments()
    }

    fn may_fragment(&self) -> bool {
        self.inner.may_fragment()
    }
}

/// Wraps a bound socket for quinn, through the link when a profile is given.
pub(crate) fn wrap_socket(
    socket: std::net::UdpSocket,
    link: Option<LinkProfile>,
    runtime: &dyn Runtime,
) -> io::Result<Arc<dyn AsyncUdpSocket>> {
    let spare = socket.try_clone();
    let inner = match runtime.wrap_udp_socket(socket) {
        Ok(s) => s,
        // quinn's UDP layer could not set up its socket options (a network stack without ECN or packet info, as
        // Windows programs under Wine): the same socket as plain datagrams.
        Err(e) => {
            let s = spare.map_err(|_| io::Error::new(e.kind(), e.to_string()))?;
            log::warn!("online: the network stack refused an option ({e}); plain datagrams instead");
            crate::plain_socket::PlainSocket::wrap(s)?
        }
    };
    Ok(match link {
        Some(profile) if !profile.is_perfect() => {
            Arc::new(LossySocket { inner, rng: Mutex::new(Rng(profile.seed)), profile, made: std::time::Instant::now() })
        }
        _ => inner,
    })
}

/// [`wrap_socket`] for a layer that rewrites packets (the relay's): quinn's own UDP layer may hand over several packets
/// at once, so this one always takes them one by one.
pub(crate) fn wrap_socket_plain(
    socket: std::net::UdpSocket,
    link: Option<LinkProfile>,
) -> io::Result<Arc<dyn AsyncUdpSocket>> {
    let inner = crate::plain_socket::PlainSocket::wrap(socket)?;
    Ok(match link {
        Some(profile) if !profile.is_perfect() => {
            Arc::new(LossySocket { inner, rng: Mutex::new(Rng(profile.seed)), profile, made: std::time::Instant::now() })
        }
        _ => inner,
    })
}
