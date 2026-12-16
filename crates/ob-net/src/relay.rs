//! The relay: when two games cannot reach each other directly, a relay server (`ob-server --relay`, which runs beside
//! the meeting server and on its port) forwards their packets. It forwards only what the games already encrypt (QUIC
//! with the room's secret proven inside it), so it can neither read a join nor take one over.
//!
//! - **Wire**: plain UDP datagrams to the relay's address, a TURN-like channel header in front of each relayed packet
//!   (`[0x10][channel: u32 big endian][packet]`). The first byte of a relay message is below 0x40, which a QUIC packet's
//!   never is (its fixed bit is set), so the relay shares the meeting server's port with QUIC.
//! - **Control** messages are all [`MIN_CONTROL`] bytes long (padded) and are answered with at most as many bytes
//!   ([`Msg::Challenge`] is the first answer to an address nobody has validated: a cookie it must send back, so a
//!   spoofed source address gets no larger answer than it sent, and no channel).
//! - **Channels**: a joiner opens one ([`RelayHandle::open`]) after it looked the room up at the meeting server; the
//!   room's host keeps itself known to the relay with [`RelayHandle::host_hello`] (its registration token proves it is
//!   the host). The host's socket maps every channel to an address of its own ([`synthetic_addr`]), so the game's
//!   server tells relayed joiners apart (its limit per address counts them one by one, not as the relay's one address).
//! - [`RelaySocket`] is that mapping, a QUIC socket layer: addresses of channels out, plain packets for everything else.
//!   [`DemuxSocket`] is the relay server's side: it hands relay messages to a [`RelayService`] and QUIC on.

use crate::pake::RoomId;
use quinn::{
    AsyncUdpSocket, UdpPoller,
    udp::{RecvMeta, Transmit},
};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::io::{self, IoSliceMut};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

/// Length of every control message (requests are padded to it; no answer is longer).
pub const MIN_CONTROL: usize = 48;
/// Bytes of the cookie that proves an address.
pub const COOKIE_LEN: usize = 16;
/// Bytes in front of a relayed packet.
pub const DATA_HEADER: usize = 5;
/// Longest relayed packet (QUIC's own never exceeds the path MTU).
pub const MAX_PAYLOAD: usize = 1472;
/// Most channels a host's socket remembers an address for (the oldest is forgotten first).
pub const MAX_HOST_CHANNELS: usize = 4096;

const T_OPEN: u8 = 0x01;
const T_HOST: u8 = 0x02;
const T_CHALLENGE: u8 = 0x03;
const T_OPENED: u8 = 0x04;
const T_HOST_OK: u8 = 0x05;
const T_REFUSED: u8 = 0x06;
const T_DATA: u8 = 0x10;

/// Whether a datagram's first byte makes it a relay message (QUIC's never is).
/// The QUIC endpoint settings every endpoint of this crate uses: the fixed bit is never greased, so that a first
/// byte below 0x40 can only be a relay message.
pub fn endpoint_config() -> quinn::EndpointConfig {
    let mut c = quinn::EndpointConfig::default();
    c.grease_quic_bit(false);
    c
}

pub fn is_relay_byte(b: u8) -> bool {
    b < 0x40
}

/// Why the relay refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// This address did not look the room up at the meeting server (lately).
    NotLookedUp = 1,
    /// No host of that room is connected to the relay.
    NoHost = 2,
    /// A cap is reached (channels per address, per room, in all).
    Full = 3,
    /// The host token is wrong.
    BadToken = 4,
}

impl Why {
    fn from_byte(b: u8) -> Option<Why> {
        Some(match b {
            1 => Why::NotLookedUp,
            2 => Why::NoHost,
            3 => Why::Full,
            4 => Why::BadToken,
            _ => return None,
        })
    }
}

impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Why::NotLookedUp => "the relay only serves a player who looked the room up first",
            Why::NoHost => "the room's host is not connected to the relay",
            Why::Full => "the relay is full",
            Why::BadToken => "the relay did not accept the host's token",
        })
    }
}

/// A relay message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Msg<'a> {
    /// Joiner to relay: open a channel to the host of `room`.
    Open {
        room: RoomId,
        cookie: [u8; COOKIE_LEN],
    },
    /// Host to relay: this address is the host of `room` (`token` is the registration's token).
    HostHello {
        room: RoomId,
        token: [u8; 16],
        cookie: [u8; COOKIE_LEN],
    },
    /// Relay to an address that is not proven yet: send the request again with this cookie.
    Challenge {
        cookie: [u8; COOKIE_LEN],
    },
    Opened {
        channel: u32,
    },
    HostOk,
    Refused(Why),
    /// A packet on a channel, either way.
    Data {
        channel: u32,
        payload: &'a [u8],
    },
}

fn room3(r: RoomId) -> [u8; 3] {
    let b = r.bits().to_be_bytes();
    [b[1], b[2], b[3]]
}

fn room_of(b: &[u8]) -> RoomId {
    RoomId::from_bits(u32::from_be_bytes([0, b[0], b[1], b[2]]))
}

impl Msg<'_> {
    pub fn encode(&self) -> Vec<u8> {
        let mut v = Vec::new();
        match self {
            Msg::Open { room, cookie } => {
                v.push(T_OPEN);
                v.extend_from_slice(&room3(*room));
                v.extend_from_slice(cookie);
                v.resize(MIN_CONTROL, 0);
            }
            Msg::HostHello { room, token, cookie } => {
                v.push(T_HOST);
                v.extend_from_slice(&room3(*room));
                v.extend_from_slice(token);
                v.extend_from_slice(cookie);
                v.resize(MIN_CONTROL, 0);
            }
            Msg::Challenge { cookie } => {
                v.push(T_CHALLENGE);
                v.extend_from_slice(cookie);
            }
            Msg::Opened { channel } => {
                v.push(T_OPENED);
                v.extend_from_slice(&channel.to_be_bytes());
            }
            Msg::HostOk => v.push(T_HOST_OK),
            Msg::Refused(w) => v.extend_from_slice(&[T_REFUSED, *w as u8]),
            Msg::Data { channel, payload } => {
                v.push(T_DATA);
                v.extend_from_slice(&channel.to_be_bytes());
                v.extend_from_slice(payload);
            }
        }
        v
    }
}

impl<'a> Msg<'a> {
    /// Reads a message; `None` for anything that is not exactly one (wrong length, unknown type).
    pub fn decode(b: &'a [u8]) -> Option<Msg<'a>> {
        let (&t, rest) = b.split_first()?;
        let cookie_at = |i: usize| -> [u8; COOKIE_LEN] { rest[i..i + COOKIE_LEN].try_into().expect("length checked") };
        match t {
            T_OPEN if b.len() == MIN_CONTROL => Some(Msg::Open { room: room_of(rest), cookie: cookie_at(3) }),
            T_HOST if b.len() == MIN_CONTROL => Some(Msg::HostHello {
                room: room_of(rest),
                token: rest[3..19].try_into().expect("length checked"),
                cookie: cookie_at(19),
            }),
            T_CHALLENGE if b.len() == 1 + COOKIE_LEN => Some(Msg::Challenge { cookie: cookie_at(0) }),
            T_OPENED if b.len() == 5 => Some(Msg::Opened { channel: u32::from_be_bytes(rest.try_into().ok()?) }),
            T_HOST_OK if b.len() == 1 => Some(Msg::HostOk),
            T_REFUSED if b.len() == 2 => Some(Msg::Refused(Why::from_byte(rest[0])?)),
            T_DATA if b.len() >= DATA_HEADER && b.len() <= DATA_HEADER + MAX_PAYLOAD => {
                Some(Msg::Data { channel: u32::from_be_bytes(rest[..4].try_into().ok()?), payload: &rest[4..] })
            }
            _ => None,
        }
    }
}

fn canonical(a: SocketAddr) -> SocketAddr {
    SocketAddr::new(a.ip().to_canonical(), a.port())
}

/// The cookie for `addr` under the relay's secret `key`: only an address that got it from the relay can send it back.
pub fn cookie_for(key: &[u8; 32], addr: SocketAddr) -> [u8; COOKIE_LEN] {
    let a = canonical(addr);
    let mut h = Sha256::new();
    h.update(b"overbright-relay-cookie");
    h.update(key);
    match a.ip() {
        IpAddr::V4(v) => h.update(v.octets()),
        IpAddr::V6(v) => h.update(v.octets()),
    }
    h.update(a.port().to_be_bytes());
    let d = h.finalize();
    d[..COOKIE_LEN].try_into().expect("32 >= 16")
}

/// The address a game's socket shows for a relayed peer (RFC 2544 benchmark range: nothing real lives there). A joiner
/// has one, the host one per channel.
pub fn synthetic_addr(index: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::new(198, 18, (index >> 8) as u8, index as u8)), 9)
}

/// Whether `a` is one of [`synthetic_addr`]'s.
pub fn is_synthetic(a: SocketAddr) -> bool {
    matches!(canonical(a).ip(), IpAddr::V4(v) if v.octets()[..2] == [198, 18]) && a.port() == 9
}

/// Why a relay call failed.
#[derive(Debug, PartialEq, Eq)]
pub enum RelayError {
    Refused(Why),
    /// The relay did not answer in time.
    TimedOut,
}

impl fmt::Display for RelayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RelayError::Refused(w) => write!(f, "{w}"),
            RelayError::TimedOut => f.write_str("the relay did not answer"),
        }
    }
}

impl std::error::Error for RelayError {}

enum Pending {
    Open(RoomId),
    Host(RoomId, [u8; 16]),
}

#[derive(Default)]
struct St {
    cookie: Option<[u8; COOKIE_LEN]>,
    pending: Option<Pending>,
    opened: Option<u32>,
    refused: Option<Why>,
    host_ok: bool,
    /// Host side: channel to the index of its synthetic address, the way back, and the order they came in.
    to_synth: HashMap<u32, u16>,
    from_synth: HashMap<u16, u32>,
    order: VecDeque<u32>,
    next: u16,
}

struct Shared {
    inner: Arc<dyn AsyncUdpSocket>,
    relay: SocketAddr,
    mapped: bool,
    joiner: bool,
    st: Mutex<St>,
    notify: tokio::sync::Notify,
}

impl Shared {
    fn st(&self) -> std::sync::MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn send(&self, dest: SocketAddr, data: &[u8]) {
        let _ = self.inner.try_send(&Transmit {
            destination: dest,
            ecn: None,
            contents: data,
            segment_size: None,
            src_ip: None,
        });
    }

    fn send_pending(&self) {
        let (msg, cookie) = {
            let st = self.st();
            (
                st.pending.as_ref().map(|p| match p {
                    Pending::Open(r) => (Some(*r), None),
                    Pending::Host(r, t) => (Some(*r), Some(*t)),
                }),
                st.cookie.unwrap_or([0; COOKIE_LEN]),
            )
        };
        if let Some((Some(room), token)) = msg {
            let m = match token {
                None => Msg::Open { room, cookie },
                Some(token) => Msg::HostHello { room, token, cookie },
            };
            self.send(self.relay, &m.encode());
        }
    }

    /// The address a channel shows as (as the socket reports it to quinn).
    fn show(&self, a: SocketAddr) -> SocketAddr {
        if self.mapped {
            SocketAddr::new(
                match a.ip() {
                    IpAddr::V4(v) => IpAddr::V6(v.to_ipv6_mapped()),
                    v => v,
                },
                a.port(),
            )
        } else {
            a
        }
    }

    /// A message from the relay: `Some(index of the payload)` plus the address to show for a relayed packet.
    fn from_relay(&self, pkt: &[u8]) -> Option<(usize, SocketAddr)> {
        match Msg::decode(pkt)? {
            Msg::Data { channel, .. } => {
                let mut st = self.st();
                if self.joiner {
                    return (st.opened == Some(channel)).then(|| (DATA_HEADER, self.show(synthetic_addr(0))));
                }
                let idx = match st.to_synth.get(&channel) {
                    Some(i) => *i,
                    None => {
                        if st.order.len() >= MAX_HOST_CHANNELS {
                            if let Some(old) = st.order.pop_front() {
                                if let Some(i) = st.to_synth.remove(&old) {
                                    st.from_synth.remove(&i);
                                }
                            }
                        }
                        let mut i = st.next;
                        while i == 0 || st.from_synth.contains_key(&i) {
                            i = i.wrapping_add(1);
                        }
                        st.next = i.wrapping_add(1);
                        st.to_synth.insert(channel, i);
                        st.from_synth.insert(i, channel);
                        st.order.push_back(channel);
                        i
                    }
                };
                Some((DATA_HEADER, self.show(synthetic_addr(idx))))
            }
            Msg::Challenge { cookie } => {
                let resend = {
                    let mut st = self.st();
                    let fresh = st.cookie != Some(cookie);
                    st.cookie = Some(cookie);
                    fresh && st.pending.is_some()
                };
                if resend {
                    self.send_pending();
                }
                None
            }
            Msg::Opened { channel } => {
                let mut st = self.st();
                if matches!(st.pending, Some(Pending::Open(_))) {
                    st.opened = Some(channel);
                    st.pending = None;
                    drop(st);
                    self.notify.notify_one();
                }
                None
            }
            Msg::HostOk => {
                self.st().host_ok = true;
                None
            }
            Msg::Refused(w) => {
                let mut st = self.st();
                st.refused = Some(w);
                st.pending = match st.pending.take() {
                    Some(Pending::Host(..)) => None,
                    other => other,
                };
                drop(st);
                self.notify.notify_one();
                None
            }
            _ => None,
        }
    }

    fn channel_for(&self, dest: SocketAddr) -> Option<u32> {
        let st = self.st();
        if self.joiner {
            return st.opened;
        }
        let o = canonical(dest).ip();
        let IpAddr::V4(v) = o else { return None };
        let o = v.octets();
        st.from_synth.get(&(((o[2] as u16) << 8) | o[3] as u16)).copied()
    }
}

/// The game's side of the relay: what it asks of it and what it knows.
#[derive(Clone)]
pub struct RelayHandle {
    sh: Arc<Shared>,
}

impl RelayHandle {
    /// Host: tell the relay this socket is the host of `room` (call it again every few seconds: a host the relay
    /// has not heard from for a while is dropped). `token` is the registration's ([`crate::rendezvous::Registered::token`]).
    pub fn host_hello(&self, room: RoomId, token: [u8; 16]) {
        self.sh.st().pending = Some(Pending::Host(room, token));
        self.sh.send_pending();
    }

    /// Whether the relay has accepted this host (a [`Msg::HostOk`] came).
    pub fn host_ok(&self) -> bool {
        self.sh.st().host_ok
    }

    /// Host: how many relayed joiners this socket has an address for now.
    pub fn channels(&self) -> usize {
        self.sh.st().to_synth.len()
    }

    /// Joiner: opens a channel to the host of `room` (the relay checks this address looked the room up). Returns the
    /// address to connect to: the host as the socket shows it.
    pub async fn open(&self, room: RoomId, timeout: Duration) -> Result<SocketAddr, RelayError> {
        {
            let mut st = self.sh.st();
            st.pending = Some(Pending::Open(room));
            st.opened = None;
            st.refused = None;
        }
        let end = tokio::time::Instant::now() + timeout;
        loop {
            self.sh.send_pending();
            let step = (end - tokio::time::Instant::now().min(end)).min(Duration::from_millis(300));
            if step.is_zero() {
                return Err(RelayError::TimedOut);
            }
            let _ = tokio::time::timeout(step, self.sh.notify.notified()).await;
            let st = self.sh.st();
            if st.opened.is_some() {
                return Ok(self.sh.show(synthetic_addr(0)));
            }
            if let Some(w) = st.refused {
                return Err(RelayError::Refused(w));
            }
        }
    }
}

/// The QUIC socket layer that maps relay channels to synthetic addresses (see the module doc). The inner socket must
/// deliver one datagram per receive ([`crate::plain_socket`]).
pub struct RelaySocket {
    sh: Arc<Shared>,
}

impl fmt::Debug for RelaySocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RelaySocket(via {})", self.sh.relay)
    }
}

impl RelaySocket {
    /// `joiner`: this socket opens one channel to a host; otherwise it is a host's, with one address per joiner.
    pub fn new(
        inner: Arc<dyn AsyncUdpSocket>,
        relay: SocketAddr,
        joiner: bool,
    ) -> io::Result<(Arc<dyn AsyncUdpSocket>, RelayHandle)> {
        let mapped = inner.local_addr()?.is_ipv6();
        let relay = canonical(relay);
        let relay = if mapped {
            SocketAddr::new(
                match relay.ip() {
                    IpAddr::V4(v) => IpAddr::V6(v.to_ipv6_mapped()),
                    v => v,
                },
                relay.port(),
            )
        } else {
            relay
        };
        let sh = Arc::new(Shared {
            inner,
            relay,
            mapped,
            joiner,
            st: Mutex::new(St::default()),
            notify: tokio::sync::Notify::new(),
        });
        Ok((Arc::new(RelaySocket { sh: sh.clone() }), RelayHandle { sh }))
    }
}

impl AsyncUdpSocket for RelaySocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        self.sh.inner.clone().create_io_poller()
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        if !is_synthetic(t.destination) {
            return self.sh.inner.try_send(t);
        }
        let Some(channel) = self.sh.channel_for(t.destination) else { return Ok(()) };
        if t.contents.len() > MAX_PAYLOAD {
            return Ok(());
        }
        let mut v = Vec::with_capacity(DATA_HEADER + t.contents.len());
        v.push(T_DATA);
        v.extend_from_slice(&channel.to_be_bytes());
        v.extend_from_slice(t.contents);
        self.sh.inner.try_send(&Transmit {
            destination: self.sh.relay,
            ecn: None,
            contents: &v,
            segment_size: None,
            src_ip: t.src_ip,
        })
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
            // (The relay's address is also the meeting server's: its QUIC packets are the endpoint's own business.)
            if n == 0
                || canonical(meta[0].addr) != canonical(self.sh.relay)
                || meta[0].len == 0
                || !is_relay_byte(bufs[0][0])
            {
                return Poll::Ready(Ok(n));
            }
            let len = meta[0].len.min(bufs[0].len());
            let buf = &mut bufs[0][..len];
            match self.sh.from_relay(buf) {
                Some((start, addr)) => {
                    buf.copy_within(start..len, 0);
                    meta[0].len = len - start;
                    meta[0].stride = len - start;
                    meta[0].addr = addr;
                    return Poll::Ready(Ok(1));
                }
                None => continue,
            }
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

/// What a relay server does with a relay message: the packets to send back (and on).
pub trait RelayService: Send + Sync {
    fn handle(&self, from: SocketAddr, data: &[u8]) -> Vec<(SocketAddr, Vec<u8>)>;
}

/// The relay server's socket layer: relay messages go to the service, everything else (QUIC) on to the endpoint.
pub struct DemuxSocket {
    inner: Arc<dyn AsyncUdpSocket>,
    service: Arc<dyn RelayService>,
}

impl DemuxSocket {
    pub fn new(inner: Arc<dyn AsyncUdpSocket>, service: Arc<dyn RelayService>) -> Arc<dyn AsyncUdpSocket> {
        Arc::new(DemuxSocket { inner, service })
    }
}

impl fmt::Debug for DemuxSocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DemuxSocket")
    }
}

impl AsyncUdpSocket for DemuxSocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        self.inner.clone().create_io_poller()
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        self.inner.try_send(t)
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        loop {
            let n = match self.inner.poll_recv(cx, bufs, meta) {
                Poll::Ready(Ok(n)) => n,
                other => return other,
            };
            if n == 0 {
                return Poll::Ready(Ok(0));
            }
            let len = meta[0].len.min(bufs[0].len());
            if len == 0 || !is_relay_byte(bufs[0][0]) {
                return Poll::Ready(Ok(n));
            }
            for (to, data) in self.service.handle(canonical(meta[0].addr), &bufs[0][..len]) {
                let _ = self.inner.try_send(&Transmit {
                    destination: to,
                    ecn: None,
                    contents: &data,
                    segment_size: None,
                    src_ip: None,
                });
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.inner.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        1
    }

    fn max_receive_segments(&self) -> usize {
        1
    }

    fn may_fragment(&self) -> bool {
        self.inner.may_fragment()
    }
}

/// Where a joiner's relay is and which room it wants (see [`crate::connect_raw_via`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelayVia {
    pub relay: SocketAddr,
    pub room: RoomId,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_and_nothing_else_is_read() {
        let room = RoomId::from_bits(0xABCDE);
        let msgs = [
            Msg::Open { room, cookie: [7; 16] },
            Msg::HostHello { room, token: [9; 16], cookie: [7; 16] },
            Msg::Challenge { cookie: [1; 16] },
            Msg::Opened { channel: 0x01020304 },
            Msg::HostOk,
            Msg::Refused(Why::Full),
            Msg::Data { channel: 5, payload: b"abc" },
        ];
        for m in &msgs {
            let e = m.encode();
            assert_eq!(Msg::decode(&e).as_ref(), Some(m));
            assert!(is_relay_byte(e[0]));
            for n in 0..e.len() {
                if !matches!(m, Msg::Data { .. }) {
                    assert_eq!(Msg::decode(&e[..n]), None, "{m:?} cut at {n}");
                }
            }
            let mut long = e.clone();
            long.push(0);
            if !matches!(m, Msg::Data { .. }) {
                assert_eq!(Msg::decode(&long), None);
            }
        }
        // Requests are exactly the control length, so an answer (never longer than that) cannot amplify.
        assert_eq!(msgs[0].encode().len(), MIN_CONTROL);
        assert_eq!(msgs[1].encode().len(), MIN_CONTROL);
        assert_eq!(Msg::decode(&[0x55]), None);
        assert_eq!(Msg::decode(&[]), None);
        assert_eq!(Msg::decode(&[T_DATA, 0, 0, 0]), None);
    }

    #[test]
    fn a_quic_packet_is_never_a_relay_byte() {
        // Fixed bit (0x40) is set in every QUIC v1 header; a relay message never has it.
        for b in [0xc0u8, 0xff, 0x40, 0x41, 0x7f] {
            assert!(!is_relay_byte(b));
        }
        assert!(is_relay_byte(T_DATA) && is_relay_byte(T_OPEN));
    }

    #[test]
    fn a_cookie_belongs_to_one_address_and_one_key() {
        let a: SocketAddr = "1.2.3.4:5".parse().unwrap();
        let b: SocketAddr = "1.2.3.4:6".parse().unwrap();
        let k = [1u8; 32];
        assert_eq!(cookie_for(&k, a), cookie_for(&k, a));
        assert_ne!(cookie_for(&k, a), cookie_for(&k, b));
        assert_ne!(cookie_for(&k, a), cookie_for(&[2u8; 32], a));
        let mapped: SocketAddr = "[::ffff:1.2.3.4]:5".parse().unwrap();
        assert_eq!(cookie_for(&k, a), cookie_for(&k, mapped));
    }

    #[test]
    fn synthetic_addresses_are_distinct_and_recognised() {
        assert!(is_synthetic(synthetic_addr(0)) && is_synthetic(synthetic_addr(4095)));
        assert_ne!(synthetic_addr(1), synthetic_addr(257));
        assert!(!is_synthetic("198.18.0.1:10".parse().unwrap()));
        assert!(!is_synthetic("10.0.0.1:9".parse().unwrap()));
    }
}
