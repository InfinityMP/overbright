//! The meeting server's protocol (`ob-server --rendezvous`): a host registers the room part of its code, a joiner
//! looks the room part up and gets the host's addresses.
//!
//! - The secret part of a room code is not in any message here, so a meeting server cannot join a room or pose as the
//!   host: whoever a lookup names must still prove the secret ([`crate::pake`]).
//! - The host registers from the socket it listens on ([`register`] takes the host's own endpoint), so the address the
//!   meeting server sees is the one a joiner must reach, router mapping included.
//! - A registration lives while its connection does, and for at most [`MAX_REGISTRATION`]. Registering hands the host a
//!   handover token ([`Registered::token`]) with which the same host adds another address of its own
//!   ([`Mode::Add`], an IPv6 one beside the IPv4 one) or a successor takes the room part over ([`Mode::Takeover`]).
//! - Every message is one request on a bidirectional QUIC stream and one answer, at most [`MAX_MESSAGE`] bytes.
//!
//! The certificate of a meeting server is not checked (it holds nothing to protect, and a lookup is not trusted
//! either: a planted meeting server can only name an address whose host then fails the room secret).

use crate::pake::RoomId;
use crate::{NetError, tls};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

/// The ALPN name of a meeting-server connection. Changes with the protocol; an older build is refused.
pub const RV_ALPN: &[u8] = b"overbright-rv/1";

/// The longest request or answer.
pub const MAX_MESSAGE: usize = 512;

/// A registration ends after this long, whatever the host does (it registers again).
pub const MAX_REGISTRATION: Duration = Duration::from_secs(24 * 3600);

/// Most addresses one room part holds.
pub const MAX_CANDIDATES: usize = 4;

/// What a registration asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A new room part (the wished one when it is free, another when not).
    New,
    /// The same host adds the address this request comes from to its room part (`token` proves it).
    Add,
    /// The successor takes the room part over: its addresses are replaced by this one, the token is renewed, and
    /// the old holder's connection is ended (`token` proves it).
    Takeover,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegisterRequest {
    pub mode: Mode,
    /// The room part the host would like ([`Mode::New`]), or holds ([`Mode::Add`], [`Mode::Takeover`]).
    pub room: RoomId,
    /// The host's certificate fingerprint, handed to joiners as a hint (the secret proves the host, not this).
    pub fingerprint: [u8; crate::FINGERPRINT_LEN],
    /// The handover token ([`Mode::Add`], [`Mode::Takeover`]); ignored for [`Mode::New`].
    pub token: [u8; 16],
}

/// Why a request was not served.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Too many requests from this address; try later.
    RateLimited,
    /// The meeting server holds as many room parts as it will (in all, or for this address).
    Full,
    /// No such room part, or the token is not its token.
    BadToken,
    /// The request could not be read.
    Malformed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    Register(RegisterRequest),
    Lookup(RoomId),
    /// A lookup that also asks the host to punch towards the address this request comes from ([`crate::punch`]): sent
    /// from the joiner's own game socket, so that address is the one its router maps for it.
    Meet(RoomId),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Response {
    Registered(Registered),
    Found(Found),
    NotFound,
    Refused(Refusal),
    /// The answer to [`Request::Meet`]: the host's addresses, and the punch id the host was told too.
    Meeting(Found, [u8; crate::punch::ID_LEN]),
}

/// What the meeting server tells a registered host, on a stream it opens on the registration's connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PunchNotice {
    /// The joiner's address as the meeting server saw it (its router's mapping for the joiner's game socket).
    pub peer: SocketAddr,
    pub id: [u8; crate::punch::ID_LEN],
}

impl PunchNotice {
    pub fn encode(&self) -> Vec<u8> {
        let mut b = vec![0x90];
        b.extend_from_slice(&self.id);
        put_addr(&mut b, self.peer);
        b
    }

    pub fn decode(bytes: &[u8]) -> Option<PunchNotice> {
        let mut r = Rd(bytes);
        (r.u8()? == 0x90).then_some(())?;
        let id = r.arr()?;
        let peer = r.addr()?;
        r.end()?;
        Some(PunchNotice { peer, id })
    }
}

/// What registering granted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Registered {
    pub room: RoomId,
    pub token: [u8; 16],
    /// Seconds the registration lasts.
    pub ttl_secs: u32,
    /// The address the meeting server saw the request come from: what joiners get.
    pub observed: SocketAddr,
}

/// What a lookup found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub fingerprint: [u8; crate::FINGERPRINT_LEN],
    /// IPv4 first, then IPv6.
    pub candidates: Vec<SocketAddr>,
}

fn put_room(b: &mut Vec<u8>, r: RoomId) {
    b.extend_from_slice(&r.bits().to_be_bytes()[1..]);
}

fn put_addr(b: &mut Vec<u8>, a: SocketAddr) {
    match a.ip() {
        IpAddr::V4(ip) => {
            b.push(4);
            b.extend_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            b.push(6);
            b.extend_from_slice(&ip.octets());
        }
    }
    b.extend_from_slice(&a.port().to_be_bytes());
}

struct Rd<'a>(&'a [u8]);

impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        (self.0.len() >= n).then(|| {
            let (a, b) = self.0.split_at(n);
            self.0 = b;
            a
        })
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn arr<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N).map(|b| b.try_into().expect("length checked"))
    }
    fn room(&mut self) -> Option<RoomId> {
        let b = self.arr::<3>()?;
        Some(RoomId::from_bits(u32::from_be_bytes([0, b[0], b[1], b[2]])))
    }
    fn addr(&mut self) -> Option<SocketAddr> {
        let ip = match self.u8()? {
            4 => IpAddr::V4(Ipv4Addr::from(self.arr::<4>()?)),
            6 => IpAddr::V6(Ipv6Addr::from(self.arr::<16>()?)),
            _ => return None,
        };
        Some(SocketAddr::new(ip, u16::from_be_bytes(self.arr()?)))
    }
    fn found(&mut self) -> Option<Found> {
        let fingerprint = self.arr()?;
        let n = self.u8()? as usize;
        if n > MAX_CANDIDATES {
            return None;
        }
        let mut candidates = Vec::new();
        for _ in 0..n {
            candidates.push(self.addr()?);
        }
        Some(Found { fingerprint, candidates })
    }
    fn end(&self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

impl Request {
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        match self {
            Request::Register(r) => {
                b.push(1);
                b.push(match r.mode {
                    Mode::New => 0,
                    Mode::Add => 1,
                    Mode::Takeover => 2,
                });
                put_room(&mut b, r.room);
                b.extend_from_slice(&r.fingerprint);
                b.extend_from_slice(&r.token);
            }
            Request::Lookup(room) => {
                b.push(2);
                put_room(&mut b, *room);
            }
            Request::Meet(room) => {
                b.push(3);
                put_room(&mut b, *room);
            }
        }
        b
    }

    pub fn decode(bytes: &[u8]) -> Option<Request> {
        let mut r = Rd(bytes);
        let q = match r.u8()? {
            1 => {
                let mode = match r.u8()? {
                    0 => Mode::New,
                    1 => Mode::Add,
                    2 => Mode::Takeover,
                    _ => return None,
                };
                Request::Register(RegisterRequest { mode, room: r.room()?, fingerprint: r.arr()?, token: r.arr()? })
            }
            2 => Request::Lookup(r.room()?),
            3 => Request::Meet(r.room()?),
            _ => return None,
        };
        r.end()?;
        Some(q)
    }
}

impl Response {
    pub fn encode(&self) -> Vec<u8> {
        let mut b = Vec::new();
        match self {
            Response::Registered(g) => {
                b.push(0x81);
                put_room(&mut b, g.room);
                b.extend_from_slice(&g.token);
                b.extend_from_slice(&g.ttl_secs.to_be_bytes());
                put_addr(&mut b, g.observed);
            }
            Response::Found(f) => {
                b.push(0x82);
                b.extend_from_slice(&f.fingerprint);
                b.push(f.candidates.len().min(MAX_CANDIDATES) as u8);
                for a in f.candidates.iter().take(MAX_CANDIDATES) {
                    put_addr(&mut b, *a);
                }
            }
            Response::Meeting(f, id) => {
                b.push(0x85);
                b.extend_from_slice(id);
                b.extend_from_slice(&f.fingerprint);
                b.push(f.candidates.len().min(MAX_CANDIDATES) as u8);
                for a in f.candidates.iter().take(MAX_CANDIDATES) {
                    put_addr(&mut b, *a);
                }
            }
            Response::NotFound => b.push(0x83),
            Response::Refused(why) => {
                b.push(0x84);
                b.push(match why {
                    Refusal::RateLimited => 0,
                    Refusal::Full => 1,
                    Refusal::BadToken => 2,
                    Refusal::Malformed => 3,
                });
            }
        }
        b
    }

    pub fn decode(bytes: &[u8]) -> Option<Response> {
        let mut r = Rd(bytes);
        let a = match r.u8()? {
            0x81 => Response::Registered(Registered {
                room: r.room()?,
                token: r.arr()?,
                ttl_secs: u32::from_be_bytes(r.arr()?),
                observed: r.addr()?,
            }),
            0x82 => Response::Found(r.found()?),
            0x85 => {
                let id = r.arr()?;
                Response::Meeting(r.found()?, id)
            }
            0x83 => Response::NotFound,
            0x84 => Response::Refused(match r.u8()? {
                0 => Refusal::RateLimited,
                1 => Refusal::Full,
                2 => Refusal::BadToken,
                3 => Refusal::Malformed,
                _ => return None,
            }),
            _ => return None,
        };
        r.end()?;
        Some(a)
    }
}

/// Why a client call failed.
#[derive(Debug)]
pub enum RvError {
    /// The meeting server could not be reached or did not answer in time.
    Net(NetError),
    /// It answered with something that is not this protocol.
    Protocol,
    /// It refused.
    Refused(Refusal),
}

impl std::fmt::Display for RvError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RvError::Net(e) => write!(f, "meeting server: {e}"),
            RvError::Protocol => write!(f, "meeting server: unreadable answer"),
            RvError::Refused(Refusal::RateLimited) => write!(f, "meeting server: too many requests, try again later"),
            RvError::Refused(Refusal::Full) => write!(f, "meeting server: full"),
            RvError::Refused(Refusal::BadToken) => write!(f, "meeting server: no such room, or not yours"),
            RvError::Refused(Refusal::Malformed) => write!(f, "meeting server: request not understood"),
        }
    }
}

impl std::error::Error for RvError {}

impl From<NetError> for RvError {
    fn from(e: NetError) -> Self {
        RvError::Net(e)
    }
}

/// A live registration: the host keeps the connection, and the registration ends when it is dropped or closed.
pub struct Registration {
    pub granted: Registered,
    pub conn: quinn::Connection,
}

/// The close code a meeting server ends a connection with when its operator's rule put the player out; the close
/// reason holds the words for the player (why, and for how long).
pub const CLOSED_BY_OPERATOR: u32 = 3;

/// The operator's words, when the meeting server ended `conn` with [`CLOSED_BY_OPERATOR`].
pub fn operator_words(conn: &quinn::Connection) -> Option<String> {
    match conn.close_reason()? {
        quinn::ConnectionError::ApplicationClosed(c) if c.error_code == quinn::VarInt::from_u32(CLOSED_BY_OPERATOR) => {
            let words = String::from_utf8_lossy(&c.reason).chars().filter(|c| !c.is_control()).take(200).collect();
            Some(words).filter(|w: &String| !w.is_empty())
        }
        _ => None,
    }
}

async fn exchange(conn: &quinn::Connection, req: &Request, timeout: Duration) -> Result<Response, RvError> {
    let fail = |e: &dyn std::fmt::Display| NetError::Connect(operator_words(conn).unwrap_or_else(|| e.to_string()));
    let io = async {
        let (mut send, mut recv) = conn.open_bi().await.map_err(|e| fail(&e))?;
        send.write_all(&req.encode()).await.map_err(|e| fail(&e))?;
        send.finish().map_err(|e| fail(&e))?;
        recv.read_to_end(MAX_MESSAGE).await.map_err(|e| fail(&e))
    };
    let bytes = match tokio::time::timeout(timeout, io).await {
        Ok(r) => r?,
        Err(_) => return Err(NetError::Connect("the meeting server did not answer".into()).into()),
    };
    Response::decode(&bytes).ok_or(RvError::Protocol)
}

async fn dial(ep: &quinn::Endpoint, rv: SocketAddr, timeout: Duration) -> Result<quinn::Connection, RvError> {
    let connecting = ep
        .connect_with(tls::rendezvous_client_config()?, rv, tls::SERVER_NAME)
        .map_err(|e| NetError::Connect(e.to_string()))?;
    match tokio::time::timeout(timeout, connecting).await {
        Ok(Ok(c)) => Ok(c),
        Ok(Err(e)) => Err(NetError::Connect(e.to_string()).into()),
        Err(_) => Err(NetError::Connect("timed out".into()).into()),
    }
}

/// Registers with the meeting server at `rv` **from `endpoint`**, the endpoint the host listens on, so the meeting
/// server sees the host's own address and port (the one its router maps for the listening socket). Returns with the
/// connection that holds the registration.
pub async fn register(
    endpoint: &quinn::Endpoint,
    rv: SocketAddr,
    req: RegisterRequest,
    timeout: Duration,
) -> Result<Registration, RvError> {
    crate::note_attempt();
    let conn = dial(endpoint, rv, timeout).await?;
    match exchange(&conn, &Request::Register(req), timeout).await {
        Ok(Response::Registered(granted)) => Ok(Registration { granted, conn }),
        Ok(Response::Refused(why)) => {
            conn.close(0u32.into(), b"");
            Err(RvError::Refused(why))
        }
        Ok(_) => Err(RvError::Protocol),
        Err(e) => Err(e),
    }
}

/// Looks `room` up at `rv` from a socket of its own. `None`: no host is registered under it.
pub async fn lookup(
    rv: SocketAddr,
    room: RoomId,
    link: Option<crate::LinkProfile>,
    timeout: Duration,
) -> Result<Option<Found>, RvError> {
    crate::note_attempt();
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let bind: SocketAddr = if rv.is_ipv6() { "[::]:0".parse().unwrap() } else { "0.0.0.0:0".parse().unwrap() };
    let socket = crate::link::wrap_socket(std::net::UdpSocket::bind(bind).map_err(NetError::from)?, link, &*runtime)
        .map_err(NetError::from)?;
    let ep = quinn::Endpoint::new_with_abstract_socket(quinn::EndpointConfig::default(), None, socket, runtime)
        .map_err(NetError::from)?;
    let conn = dial(&ep, rv, timeout).await?;
    let r = exchange(&conn, &Request::Lookup(room), timeout).await;
    conn.close(0u32.into(), b"");
    match r? {
        Response::Found(f) => Ok(Some(f)),
        Response::NotFound => Ok(None),
        Response::Refused(why) => Err(RvError::Refused(why)),
        Response::Registered(_) | Response::Meeting(..) => Err(RvError::Protocol),
    }
}

/// Asks the meeting server at `rv`, **from `endpoint`** (the joiner's game socket), for `room`'s host and for a punch:
/// the host is told this endpoint's address as the meeting server sees it, and both get the same punch id. With
/// `punch` false it is a plain lookup over that endpoint. `None`: no host is registered under it.
pub async fn meet(
    endpoint: &quinn::Endpoint,
    rv: SocketAddr,
    room: RoomId,
    punch: bool,
    timeout: Duration,
) -> Result<Option<(Found, Option<[u8; crate::punch::ID_LEN]>)>, RvError> {
    crate::note_attempt();
    let conn = dial(endpoint, rv, timeout).await?;
    let req = if punch { Request::Meet(room) } else { Request::Lookup(room) };
    let r = exchange(&conn, &req, timeout).await;
    conn.close(0u32.into(), b"");
    match r? {
        Response::Found(f) => Ok(Some((f, None))),
        Response::Meeting(f, id) => Ok(Some((f, Some(id)))),
        Response::NotFound => Ok(None),
        Response::Refused(why) => Err(RvError::Refused(why)),
        Response::Registered(_) => Err(RvError::Protocol),
    }
}

/// Host: answers the meeting server's punch notices on a registration's connection until it ends, calling `on` for
/// each (the host then punches towards the joiner from its listening socket).
pub async fn serve_notices(conn: quinn::Connection, on: impl Fn(PunchNotice)) {
    while let Ok((mut send, mut recv)) = conn.accept_bi().await {
        let Ok(Ok(bytes)) = tokio::time::timeout(Duration::from_secs(5), recv.read_to_end(MAX_MESSAGE)).await else {
            continue;
        };
        let _ = send.finish();
        if let Some(n) = PunchNotice::decode(&bytes) {
            on(n);
        }
    }
}

/// [`lookup`] for a caller without an async runtime of its own (the game's join thread, tools).
pub fn lookup_blocking(rv: SocketAddr, room: RoomId, timeout: Duration) -> Result<Option<Found>, RvError> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(NetError::from)?;
    rt.block_on(lookup(rv, room, None, timeout))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reg(mode: Mode) -> RegisterRequest {
        RegisterRequest { mode, room: RoomId::from_bits(0xABCDE), fingerprint: [7; 16], token: [9; 16] }
    }

    #[test]
    fn every_message_survives_its_own_encoding() {
        for m in [Mode::New, Mode::Add, Mode::Takeover] {
            let q = Request::Register(reg(m));
            assert_eq!(Request::decode(&q.encode()), Some(q));
        }
        let q = Request::Lookup(RoomId::from_bits(5));
        assert_eq!(Request::decode(&q.encode()), Some(q));
        let q = Request::Meet(RoomId::from_bits(6));
        assert_eq!(Request::decode(&q.encode()), Some(q));
        for peer in ["203.0.113.5:27020", "[2001:db8::7]:5000"] {
            let n = PunchNotice { peer: peer.parse().unwrap(), id: [4; 16] };
            assert_eq!(PunchNotice::decode(&n.encode()), Some(n));
            let e = n.encode();
            for k in 0..e.len() {
                assert_eq!(PunchNotice::decode(&e[..k]), None);
            }
        }
        let v4: SocketAddr = "203.0.113.5:27020".parse().unwrap();
        let v6: SocketAddr = "[2001:db8::7]:5000".parse().unwrap();
        for a in [
            Response::Registered(Registered {
                room: RoomId::from_bits(1),
                token: [3; 16],
                ttl_secs: 86400,
                observed: v6,
            }),
            Response::Found(Found { fingerprint: [1; 16], candidates: vec![v4, v6] }),
            Response::Found(Found { fingerprint: [1; 16], candidates: vec![] }),
            Response::Meeting(Found { fingerprint: [2; 16], candidates: vec![v4] }, [8; 16]),
            Response::NotFound,
            Response::Refused(Refusal::RateLimited),
            Response::Refused(Refusal::Full),
            Response::Refused(Refusal::BadToken),
            Response::Refused(Refusal::Malformed),
        ] {
            assert_eq!(Response::decode(&a.encode()), Some(a));
        }
    }

    #[test]
    fn a_cut_or_padded_or_unknown_message_is_not_read() {
        let q = Request::Register(reg(Mode::New)).encode();
        for n in 0..q.len() {
            assert_eq!(Request::decode(&q[..n]), None, "cut at {n}");
        }
        let mut long = q.clone();
        long.push(0);
        assert_eq!(Request::decode(&long), None);
        let mut bad_mode = q.clone();
        bad_mode[1] = 9;
        assert_eq!(Request::decode(&bad_mode), None);
        assert_eq!(Request::decode(&[0x55]), None);
        let a =
            Response::Found(Found { fingerprint: [1; 16], candidates: vec!["1.2.3.4:5".parse().unwrap()] }).encode();
        for n in 0..a.len() {
            assert_eq!(Response::decode(&a[..n]), None, "cut at {n}");
        }
        // A found list that claims more addresses than the limit.
        let mut many = vec![0x82];
        many.extend_from_slice(&[0; 16]);
        many.push(200);
        assert_eq!(Response::decode(&many), None);
    }

    #[test]
    fn a_request_holds_no_room_for_the_secret() {
        // The secret part of a code is 30 bits that never leave the games: no message has a field for it, and the
        // longest request is what the fields above add up to.
        assert_eq!(Request::Register(reg(Mode::New)).encode().len(), 1 + 1 + 3 + 16 + 16);
        assert_eq!(Request::Lookup(RoomId::from_bits(1)).encode().len(), 1 + 3);
    }
}
