//! Hole punching: two games behind routers send each other small packets at the moment the meeting server names, so
//! each router has seen its own game write to the other one and lets the answers in. The encrypted connection then
//! starts on the address that answered.
//!
//! - **Wire**: a punch is [`PUNCH_LEN`] bytes, `[0x20 or 0x21][id: 16 bytes]` (0x20 a punch, 0x21 its answer). The
//!   first byte is below 0x40, which a QUIC packet's never is (its fixed bit is set, [`crate::relay::endpoint_config`]
//!   never greases it), and is not a relay message type either. The id comes from the meeting server, which hands the
//!   same one to the host and the joiner, so a game answers only a punch it was told to expect.
//! - **One socket**: punches go out over the very socket the game's QUIC endpoint uses (the host's listening one, the
//!   joiner's own), because the router maps that socket; a punch from another socket would open a different hole.
//! - **Filtered before QUIC**: [`PunchSocket`] is the innermost socket layer. Every datagram whose first byte is in
//!   0x20..=0x2F is taken out here, whatever its length, so QUIC (and the relay layer above it) never sees one.
//! - **No amplification**: an answer is as long as the punch it answers, and only an expected id from an expected
//!   address gets one.

use quinn::{
    AsyncUdpSocket, UdpPoller,
    udp::{RecvMeta, Transmit},
};
use std::collections::HashMap;
use std::fmt;
use std::io::{self, IoSliceMut};
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

/// Length of a punch and of its answer.
pub const PUNCH_LEN: usize = 17;
/// Bytes of a punch's id.
pub const ID_LEN: usize = 16;
/// How often a punch goes out while punching.
pub const PUNCH_EVERY: Duration = Duration::from_millis(50);
/// How long a game keeps punching after the meeting server asked it to.
pub const PUNCH_FOR: Duration = Duration::from_secs(4);
/// Ids a socket remembers at once (the oldest is forgotten first).
const MAX_IDS: usize = 64;

const T_PUNCH: u8 = 0x20;
const T_ANSWER: u8 = 0x21;

/// Whether a datagram's first byte is in the punch range (taken out before QUIC, whatever the rest).
pub fn is_punch_byte(b: u8) -> bool {
    (0x20..=0x2F).contains(&b)
}

/// A punch (`answer` false) or its answer, as sent.
pub fn encode(id: &[u8; ID_LEN], answer: bool) -> [u8; PUNCH_LEN] {
    let mut p = [0u8; PUNCH_LEN];
    p[0] = if answer { T_ANSWER } else { T_PUNCH };
    p[1..].copy_from_slice(id);
    p
}

/// Reads a punch: `(id, is_answer)`, `None` for anything that is not exactly one.
pub fn decode(b: &[u8]) -> Option<([u8; ID_LEN], bool)> {
    if b.len() != PUNCH_LEN {
        return None;
    }
    let answer = match b[0] {
        T_PUNCH => false,
        T_ANSWER => true,
        _ => return None,
    };
    Some((b[1..].try_into().expect("length checked"), answer))
}

fn canonical(a: SocketAddr) -> SocketAddr {
    SocketAddr::new(a.ip().to_canonical(), a.port())
}

#[derive(Default)]
struct Expect {
    peers: Vec<SocketAddr>,
    /// The first expected address a punch or an answer came from.
    answered: Option<SocketAddr>,
}

#[derive(Default)]
struct St {
    ids: HashMap<[u8; ID_LEN], Expect>,
    order: Vec<[u8; ID_LEN]>,
    /// Punch-range datagrams taken out (all of them, expected or not), for tests and logs.
    filtered: u64,
}

struct Shared {
    inner: Arc<dyn AsyncUdpSocket>,
    mapped: bool,
    st: Mutex<St>,
    notify: tokio::sync::Notify,
}

impl Shared {
    fn st(&self) -> std::sync::MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The address as this socket sends to it (an IPv6 socket sends to IPv4 peers as mapped addresses).
    fn dest(&self, a: SocketAddr) -> SocketAddr {
        match (self.mapped, a.ip()) {
            (true, IpAddr::V4(v)) => SocketAddr::new(IpAddr::V6(v.to_ipv6_mapped()), a.port()),
            _ => a,
        }
    }

    fn send(&self, to: SocketAddr, data: &[u8]) {
        let _ = self.inner.try_send(&Transmit {
            destination: self.dest(to),
            ecn: None,
            contents: data,
            segment_size: None,
            src_ip: None,
        });
    }

    /// A punch-range datagram from `from`: answers an expected punch, notes who answered.
    fn on_punch(&self, from: SocketAddr, data: &[u8]) {
        let from = canonical(from);
        let answer = {
            let mut st = self.st();
            st.filtered += 1;
            let Some((id, is_answer)) = decode(data) else { return };
            let Some(e) = st.ids.get_mut(&id) else { return };
            if !e.peers.contains(&from) {
                return;
            }
            if e.answered.is_none() {
                e.answered = Some(from);
            }
            (!is_answer).then_some(id)
        };
        if let Some(id) = answer {
            self.send(from, &encode(&id, true));
        }
        self.notify.notify_waiters();
    }
}

/// What a game asks of its punching layer.
#[derive(Clone)]
pub struct PunchHandle {
    sh: Arc<Shared>,
}

impl PunchHandle {
    /// Expect punches with `id` from `peers` (their answers are then sent, and the first one noted).
    pub fn expect(&self, id: [u8; ID_LEN], peers: &[SocketAddr]) {
        let mut st = self.sh.st();
        if !st.ids.contains_key(&id) {
            if st.order.len() >= MAX_IDS {
                let old = st.order.remove(0);
                st.ids.remove(&old);
            }
            st.order.push(id);
        }
        let e = st.ids.entry(id).or_default();
        for p in peers {
            let p = canonical(*p);
            if !e.peers.contains(&p) {
                e.peers.push(p);
            }
        }
    }

    /// Expects `id` from `peers` and punches towards them every [`PUNCH_EVERY`] for [`PUNCH_FOR`] (on a task of the
    /// current tokio runtime; it stops early once a peer answered and a few more punches went out).
    pub fn punch(&self, id: [u8; ID_LEN], peers: Vec<SocketAddr>) {
        self.expect(id, &peers);
        let sh = self.sh.clone();
        tokio::spawn(async move {
            let pkt = encode(&id, false);
            let rounds = (PUNCH_FOR.as_millis() / PUNCH_EVERY.as_millis()).max(1) as u32;
            let mut after_answer = 0;
            for _ in 0..rounds {
                for p in &peers {
                    sh.send(*p, &pkt);
                }
                if sh.st().ids.get(&id).is_some_and(|e| e.answered.is_some()) {
                    after_answer += 1;
                    // The other side may not have heard one of ours yet: a few more, then quiet.
                    if after_answer > 10 {
                        break;
                    }
                }
                tokio::time::sleep(PUNCH_EVERY).await;
            }
        });
    }

    /// The first expected address that punched or answered for `id`.
    pub fn answered(&self, id: &[u8; ID_LEN]) -> Option<SocketAddr> {
        self.sh.st().ids.get(id).and_then(|e| e.answered)
    }

    /// Waits up to `timeout` for [`PunchHandle::answered`].
    pub async fn wait_answer(&self, id: &[u8; ID_LEN], timeout: Duration) -> Option<SocketAddr> {
        let end = tokio::time::Instant::now() + timeout;
        loop {
            let n = self.sh.notify.notified();
            if let Some(a) = self.answered(id) {
                return Some(a);
            }
            let left = end.checked_duration_since(tokio::time::Instant::now())?;
            // (A short step too, so a notification between the check and the wait cannot be missed for long.)
            let _ = tokio::time::timeout(left.min(Duration::from_millis(100)), n).await;
        }
    }

    /// Punch-range datagrams this socket took out before QUIC.
    pub fn filtered(&self) -> u64 {
        self.sh.st().filtered
    }
}

/// The punching layer (see the module doc). The inner socket must deliver one datagram per receive
/// ([`crate::plain_socket`]).
pub struct PunchSocket {
    sh: Arc<Shared>,
}

impl fmt::Debug for PunchSocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PunchSocket")
    }
}

impl PunchSocket {
    pub fn new(inner: Arc<dyn AsyncUdpSocket>) -> io::Result<(Arc<dyn AsyncUdpSocket>, PunchHandle)> {
        let mapped = inner.local_addr()?.is_ipv6();
        let sh = Arc::new(Shared { inner, mapped, st: Mutex::default(), notify: tokio::sync::Notify::new() });
        Ok((Arc::new(PunchSocket { sh: sh.clone() }), PunchHandle { sh }))
    }
}

impl AsyncUdpSocket for PunchSocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        self.sh.inner.clone().create_io_poller()
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        self.sh.inner.try_send(t)
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        loop {
            let n = match self.sh.inner.poll_recv(cx, bufs, meta) {
                Poll::Ready(Ok(n)) => n,
                other => return other,
            };
            if n == 0 || meta[0].len == 0 || !is_punch_byte(bufs[0][0]) {
                return Poll::Ready(Ok(n));
            }
            let len = meta[0].len.min(bufs[0].len());
            self.sh.on_punch(meta[0].addr, &bufs[0][..len]);
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.sh.inner.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        1
    }

    fn max_receive_segments(&self) -> usize {
        1
    }

    fn may_fragment(&self) -> bool {
        self.sh.inner.may_fragment()
    }
}

/// How a joiner reached its host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathKind {
    /// Straight to the address a join code or the local network named.
    Direct,
    /// Straight to the host after both punched through their routers.
    Punched,
    /// Through the relay.
    Relayed,
}

impl PathKind {
    pub fn as_str(self) -> &'static str {
        match self {
            PathKind::Direct => "direct",
            PathKind::Punched => "punched",
            PathKind::Relayed => "relayed",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_punch_is_never_quic_nor_a_relay_message() {
        let id = [7u8; ID_LEN];
        for answer in [false, true] {
            let p = encode(&id, answer);
            assert_eq!(decode(&p), Some((id, answer)));
            assert!(is_punch_byte(p[0]));
            // QUIC sets the fixed bit (0x40) in every packet; the relay's types are below 0x20.
            assert!(p[0] < 0x40);
            assert!(crate::relay::Msg::decode(&p).is_none());
            assert!(!is_punch_byte(crate::relay::Msg::Data { channel: 1, payload: b"x" }.encode()[0]));
            assert!(!is_punch_byte(crate::relay::Msg::HostOk.encode()[0]));
            assert_eq!(decode(&p[..PUNCH_LEN - 1]), None);
            let mut long = p.to_vec();
            long.push(0);
            assert_eq!(decode(&long), None);
        }
        for b in [0x40u8, 0x41, 0x7f, 0xc0, 0xff, 0x10, 0x01] {
            assert!(!is_punch_byte(b));
        }
    }

    fn plain(addr: &str) -> Arc<dyn AsyncUdpSocket> {
        crate::plain_socket::PlainSocket::wrap(std::net::UdpSocket::bind(addr).unwrap()).unwrap()
    }

    /// Two punching layers on loopback: each expects the other's id, both punch, both see the other answer; a stranger's
    /// punch (unknown id, or the right id from an address nobody named) gets no answer; nothing of it reaches the reader
    /// above, and an ordinary datagram still does.
    #[test]
    fn punches_are_answered_only_when_expected_and_never_passed_on() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let (a, ha) = PunchSocket::new(plain("127.0.0.1:0")).unwrap();
            let (b, hb) = PunchSocket::new(plain("127.0.0.1:0")).unwrap();
            let (aa, ba) = (a.local_addr().unwrap(), b.local_addr().unwrap());
            let stranger = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            let id = [3u8; ID_LEN];
            // A reader above b: it must see the ordinary datagram and nothing else.
            let reader = {
                let b = b.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 64];
                    let mut meta = [RecvMeta::default()];
                    let n = std::future::poll_fn(|cx| {
                        let mut bufs = [IoSliceMut::new(&mut buf)];
                        b.poll_recv(cx, &mut bufs, &mut meta)
                    })
                    .await
                    .unwrap();
                    assert_eq!(n, 1);
                    buf[..meta[0].len].to_vec()
                })
            };
            // A reader above a too (as QUIC would be): the layer only sees what somebody receives.
            {
                let a = a.clone();
                tokio::spawn(async move {
                    let mut buf = [0u8; 64];
                    let mut meta = [RecvMeta::default()];
                    loop {
                        let _ = std::future::poll_fn(|cx| {
                            let mut bufs = [IoSliceMut::new(&mut buf)];
                            a.poll_recv(cx, &mut bufs, &mut meta)
                        })
                        .await;
                    }
                });
            }
            // A stranger punches b with the right id before anyone expects it, and with a wrong id after.
            stranger.send_to(&encode(&id, false), ba).unwrap();
            hb.expect(id, &[aa]);
            stranger.send_to(&encode(&[9; ID_LEN], false), ba).unwrap();
            stranger.send_to(&encode(&id, false), ba).unwrap();
            stranger.send_to(&[0x2F, 1, 2, 3], ba).unwrap();
            ha.punch(id, vec![ba]);
            assert_eq!(hb.wait_answer(&id, Duration::from_secs(3)).await, Some(aa));
            assert_eq!(ha.wait_answer(&id, Duration::from_secs(3)).await, Some(ba));
            // The stranger got no answer.
            stranger.set_nonblocking(true).unwrap();
            let mut buf = [0u8; 64];
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(stranger.recv_from(&mut buf).is_err(), "a stranger's punch was answered");
            // An ordinary datagram goes through to the reader; the punches before it did not.
            let other = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
            other.send_to(&[0xC0, 0xAB], ba).unwrap();
            assert_eq!(reader.await.unwrap(), vec![0xC0, 0xAB]);
            assert!(hb.filtered() >= 4, "filtered {}", hb.filtered());
        });
    }
}
