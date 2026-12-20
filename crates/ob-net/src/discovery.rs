//! The local network: finding a host by its room code's room part, and the lobby games on this network (#744).
//!
//! A hosted game answers UDP questions on [`DISCOVERY_PORT`] (Overbright's own port and format; the original's LAN
//! search uses UDP 9999 with packets of its own, so the two never meet). Two questions:
//!
//! - **Room part** (`OBJ?2`): the host whose room part it names answers with the port it listens on. The question
//!   and the answer carry no secret and no certificate: the joiner takes the answering address and then proves the
//!   secret to it the usual way ([`crate::pake`]), so an answer from somebody else only costs the joiner a refused
//!   connection.
//! - **Lobby query** (`OBL?4`, [`find_games`]): a host whose room has a lobby game answers with that game's name,
//!   mode, track, racers and state ([`LanGame`]), and nothing else: no player names, no code, no secret. A game
//!   opening the lobby list asks once; a host answers only while it hosts a lobby game.
//!
//! Both answers are never longer than their question, go only to private addresses (a question from a public
//! address is not answered: no reflection off a host whose port is reachable from the internet), and are rate
//! limited per address and in all ([`AnswerLimiter`]). Questions are fixed-size: a datagram of another length is not
//! a question. Every field of an answer is checked before it is used ([`decode_game`]).

use crate::pake::{RoomCode, RoomId};
use crate::NetError;
use ob_net_proto::{Access, LobbySetup, RaceMode, RaceSetup, Validate};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

/// The UDP port a hosted game listens on for the question.
pub const DISCOVERY_PORT: u16 = 27021;

const ASK: &[u8; 5] = b"OBJ?2";
const ANSWER: &[u8; 5] = b"OBJ!2";
const QUESTION_LEN: usize = 5 + 4 + 3;

/// The answer of the host whose room part is `room` to a question datagram, or None when it is not a question for it.
pub fn answer_for(question: &[u8], room: RoomId, listen_port: u16) -> Option<Vec<u8>> {
    if question.len() != QUESTION_LEN || &question[..5] != ASK || question[9..12] != room.bits().to_be_bytes()[1..] {
        return None;
    }
    let mut a = ANSWER.to_vec();
    a.extend_from_slice(&question[5..9]);
    a.extend_from_slice(&listen_port.to_be_bytes());
    Some(a)
}

/// A packet larger than the buffer it was read into: an error on Windows (WSAEMSGSIZE), where Linux cuts it short.
/// Nobody's question or answer, and not the socket's end.
pub fn oversized(e: &std::io::Error) -> bool {
    cfg!(windows) && e.raw_os_error() == Some(10040)
}

/// The directed-broadcast address of an IPv4 address on a network with `prefix` network bits, or none for a network
/// that has no such address for hosts: /0 (no real network) and /32 (a single address, nothing to broadcast to).
fn broadcast_of(addr: Ipv4Addr, prefix: u8) -> Option<Ipv4Addr> {
    if prefix == 0 || prefix >= 32 {
        return None;
    }
    Some(Ipv4Addr::from(u32::from(addr) | (u32::MAX >> prefix)))
}

/// The prefix length of an IPv4 netmask, or none when the mask is not a run of ones followed by zeros.
#[cfg(any(unix, test))]
fn prefix_of_mask(mask: u32) -> Option<u8> {
    (mask.leading_ones() + mask.trailing_zeros() == 32).then(|| mask.leading_ones() as u8)
}

/// The broadcast addresses for a list of (address, prefix length) pairs of the up networks that take broadcasts, in
/// order, without repeats. Shared by the Unix and Windows interface listings so both ask the same networks.
fn broadcasts_of(nets: impl IntoIterator<Item = (Ipv4Addr, u8)>) -> Vec<Ipv4Addr> {
    let mut out = Vec::new();
    for (addr, prefix) in nets {
        if addr.is_loopback() || addr.is_unspecified() {
            continue;
        }
        if let Some(b) = broadcast_of(addr, prefix) {
            if !out.contains(&b) {
                out.push(b);
            }
        }
    }
    out
}

/// The directed-broadcast address of every up IPv4 network of this machine that has one (Wi-Fi, Ethernet, a bridge; not
/// loopback, a point-to-point link such as a VPN tunnel, or a /32). A question sent only to 255.255.255.255 leaves by
/// the default route's network, so a game on another adapter's network, or on the network while a VPN holds the default
/// route, is never asked (#754). Unix lists the interfaces with `getifaddrs`, Windows with `GetAdaptersAddresses`; a
/// failed listing gives none: the limited broadcast and loopback still go out.
pub fn local_broadcasts() -> Vec<Ipv4Addr> {
    #[cfg(unix)]
    {
        let mut nets = Vec::new();
        let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
        // SAFETY: `getifaddrs` fills a list that stays valid until `freeifaddrs`; every pointer read below is checked
        // for null first and belongs to that list.
        unsafe {
            if libc::getifaddrs(&mut list) != 0 {
                return Vec::new();
            }
            let mut cur = list;
            while !cur.is_null() {
                let i = &*cur;
                cur = i.ifa_next;
                let flags = i.ifa_flags as libc::c_int;
                let wanted = flags & libc::IFF_UP != 0
                    && flags & libc::IFF_BROADCAST != 0
                    && flags & (libc::IFF_LOOPBACK | libc::IFF_POINTOPOINT) == 0;
                if !wanted || i.ifa_addr.is_null() || i.ifa_netmask.is_null() || (*i.ifa_addr).sa_family as libc::c_int != libc::AF_INET {
                    continue;
                }
                let addr = u32::from_be((*(i.ifa_addr as *const libc::sockaddr_in)).sin_addr.s_addr);
                let mask = u32::from_be((*(i.ifa_netmask as *const libc::sockaddr_in)).sin_addr.s_addr);
                if let Some(prefix) = prefix_of_mask(mask) {
                    nets.push((Ipv4Addr::from(addr), prefix));
                }
            }
            libc::freeifaddrs(list);
        }
        broadcasts_of(nets)
    }
    #[cfg(windows)]
    {
        broadcasts_of(windows_nets())
    }
    #[cfg(not(any(unix, windows)))]
    {
        Vec::new()
    }
}

/// The up IPv4 networks of this Windows machine: (address, prefix length) of every preferred unicast address of an
/// adapter that is up and is not loopback, a tunnel or a PPP/VPN link (those have no broadcast).
#[cfg(windows)]
fn windows_nets() -> Vec<(Ipv4Addr, u8)> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IF_TYPE_PPP,
        IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH,
    };
    use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN};
    const ERROR_BUFFER_OVERFLOW: u32 = 111;
    const IF_OPER_STATUS_UP: i32 = 1;
    const DAD_PREFERRED: i32 = 4;
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    // 8-byte units so the buffer is aligned for the adapter structs.
    let mut buf: Vec<u64> = vec![0; 4096];
    let mut len = (buf.len() * 8) as u32;
    let mut rc = 0;
    for _ in 0..3 {
        // SAFETY: the buffer is `len` bytes long and 8-aligned; the call writes at most `len` bytes and reports the
        // size it needs when that is too small.
        rc = unsafe { GetAdaptersAddresses(AF_INET as u32, flags, std::ptr::null(), buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH, &mut len) };
        if rc != ERROR_BUFFER_OVERFLOW {
            break;
        }
        buf = vec![0; (len as usize).div_ceil(8) + 64];
        len = (buf.len() * 8) as u32;
    }
    let mut out = Vec::new();
    if rc != 0 {
        return out;
    }
    // SAFETY: on success the buffer holds a linked list of adapters with their address lists, all inside `buf`, which
    // outlives this loop; every pointer is checked for null before it is read.
    unsafe {
        let mut ad = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !ad.is_null() {
            let a = &*ad;
            ad = a.Next;
            if a.OperStatus != IF_OPER_STATUS_UP || matches!(a.IfType, IF_TYPE_SOFTWARE_LOOPBACK | IF_TYPE_TUNNEL | IF_TYPE_PPP) {
                continue;
            }
            let mut u = a.FirstUnicastAddress;
            while !u.is_null() {
                let ua = &*u;
                u = ua.Next;
                let sa = ua.Address.lpSockaddr;
                if sa.is_null() || (*sa).sa_family != AF_INET || ua.DadState != DAD_PREFERRED {
                    continue;
                }
                let ip = u32::from_be((*(sa as *const SOCKADDR_IN)).sin_addr.S_un.S_addr);
                out.push((Ipv4Addr::from(ip), ua.OnLinkPrefixLength));
            }
        }
    }
    out
}

/// Where a discovery question goes: the limited broadcast, this machine, and every network's own broadcast address.
fn question_targets() -> Vec<Ipv4Addr> {
    let mut to = vec![Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST];
    for b in local_broadcasts() {
        if !to.contains(&b) {
            to.push(b);
        }
    }
    to
}

/// Asks the local network (and this machine) for the host of room `room` on `port` and collects the answers for
/// `wait`: the addresses players would connect to.
pub fn find_hosts(room: RoomId, port: u16, wait: Duration) -> Result<Vec<SocketAddr>, NetError> {
    crate::note_attempt();
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_broadcast(true)?;
    let mut nonce = [0u8; 4];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    let mut q = ASK.to_vec();
    q.extend_from_slice(&nonce);
    q.extend_from_slice(&room.bits().to_be_bytes()[1..]);
    for to in question_targets() {
        let _ = s.send_to(&q, SocketAddr::new(IpAddr::V4(to), port));
    }
    let end = Instant::now() + wait;
    let mut found: Vec<SocketAddr> = Vec::new();
    let mut buf = [0u8; 64];
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        s.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let (n, from) = match s.recv_from(&mut buf) {
            Ok(x) => x,
            Err(e) if oversized(&e) => continue,
            Err(_) => break,
        };
        if n == 11 && &buf[..5] == ANSWER && buf[5..9] == nonce && private_address(from) {
            let host = SocketAddr::new(from.ip(), u16::from_be_bytes([buf[9], buf[10]]));
            if !found.contains(&host) {
                found.push(host);
            }
        }
    }
    Ok(found)
}

/// Looks for the host of a room code on the local network. Several answering hosts (two rooms with the same room part,
/// or somebody answering falsely) are tried one after the other. Err with the words when none takes it.
pub fn join_by_room(code: RoomCode, port: u16, wait: Duration) -> Result<crate::JoinCode, NetError> {
    let hosts = find_hosts(code.room, port, wait)?;
    match hosts.len() {
        0 => Err(NetError::Connect(
            "no game with this room code is hosting on this network (is the host on the same network and online play on? Otherwise use the code with the address)"
                .into(),
        )),
        1 => Ok(crate::JoinCode::with_secret(hosts[0], code.secret)),
        _ => {
            for h in hosts {
                let c = crate::JoinCode::with_secret(h, code.secret);
                if probe(&c).is_ok() {
                    return Ok(c);
                }
            }
            Err(NetError::Connect("hosts answered on this network, but none has this code's secret".into()))
        }
    }
}

/// Connects, proves the secret and hangs up: whether the code works.
pub fn probe(code: &crate::JoinCode) -> Result<(), NetError> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let (ep, conn) = crate::connect_raw(code, None, Duration::from_secs(3)).await?;
        conn.close(0u32.into(), b"probe");
        let _ = tokio::time::timeout(Duration::from_millis(300), ep.wait_idle()).await;
        Ok(())
    })
}

/// The lobby query's tag (protocol version 4) and its answer's.
const GAMES_ASK: &[u8; 5] = b"OBL?4";
const GAMES_ANSWER: &[u8; 5] = b"OBL!4";
/// The lobby query's length: the tag, a nonce and zero padding. The padding makes the question as large as the
/// largest answer can be ([`GAME_ANSWER_MAX`]), so answering is never an amplifier.
pub const GAMES_QUESTION_LEN: usize = 64;
/// The fixed part of a lobby answer: tag, nonce, port, state, mode, track, racers, size, the name's length.
const GAME_ANSWER_FIXED: usize = 5 + 4 + 2 + 1 + 1 + 4 + 1 + 1 + 1;
/// The longest lobby answer: the fixed part and a name of [`ob_net_proto::limits::GAME_NAME_CHARS`] characters, one
/// byte each (the native font's characters are all Latin-1).
pub const GAME_ANSWER_MAX: usize = GAME_ANSWER_FIXED + ob_net_proto::limits::GAME_NAME_CHARS;
/// The most games one query keeps (the native list shows fifteen rows; more answers are dropped).
pub const MAX_FOUND_GAMES: usize = 32;

const _: () = assert!(GAME_ANSWER_MAX <= GAMES_QUESTION_LEN, "an answer is never larger than the question");

/// Where a lobby game is in its round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LanPhase {
    /// In the Game Room: players come in and mark themselves ready.
    Waiting,
    /// The host pressed Start: the countdown runs.
    Countdown,
    /// A race is loading or running.
    Racing,
}

/// What a lobby game tells the local network: its name, mode, track, racers and state. Nothing about its players.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanGame {
    /// The game's name ([`LobbySetup::name`]: 1 to 24 characters the native font draws).
    pub name: String,
    pub mode: RaceMode,
    /// The game's own track number; the receiving game drops a game whose track it does not have.
    pub track: u32,
    /// Players in the room now.
    pub racers: u8,
    /// The most it takes (2 to 8).
    pub max_players: u8,
    pub phase: LanPhase,
    /// Whether joining needs the game's join code.
    pub access: Access,
}

/// A lobby game found on the network: where to connect, and what it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundGame {
    pub addr: SocketAddr,
    pub game: LanGame,
    /// How long its answer took to come back to [`find_games`], ms (the lobby's Connection column); None when read
    /// without a query (`decode_game`).
    pub answer_ms: Option<u32>,
}

const PHASE_MASK: u8 = 0x03;
const CODE_FLAG: u8 = 0x80;

fn mode_byte(m: RaceMode) -> u8 {
    match m {
        RaceMode::Sprint => 0,
        RaceMode::Circuit => 1,
        RaceMode::Url => 2,
        RaceMode::StreetX => 3,
        RaceMode::Drag => 4,
        RaceMode::Drift => 5,
    }
}

fn mode_of(b: u8) -> Option<RaceMode> {
    Some(match b {
        0 => RaceMode::Sprint,
        1 => RaceMode::Circuit,
        2 => RaceMode::Url,
        3 => RaceMode::StreetX,
        4 => RaceMode::Drag,
        5 => RaceMode::Drift,
        _ => return None,
    })
}

/// Whether the fields hold the lobby's rules: the name rule of the room protocol (through [`LobbySetup`]'s
/// validator), 2 to 8 players, no more racers than that.
fn game_ok(g: &LanGame) -> bool {
    let setup = LobbySetup {
        name: g.name.clone(),
        race: RaceSetup { mode: g.mode, track: g.track, laps: 1, options: 0 },
        max_players: g.max_players,
        access: g.access,
    };
    setup.validate().is_ok() && g.racers >= 1 && g.racers <= g.max_players
}

/// A lobby query with this nonce.
pub fn games_question(nonce: [u8; 4]) -> [u8; GAMES_QUESTION_LEN] {
    let mut q = [0u8; GAMES_QUESTION_LEN];
    q[..5].copy_from_slice(GAMES_ASK);
    q[5..9].copy_from_slice(&nonce);
    q
}

/// The answer of a host whose lobby game is `game` and that listens on `listen_port`, to a datagram, or None when it
/// is not a lobby query (another length, tag or padding) or the game breaks the rules. The answer is never longer
/// than the question.
pub fn answer_games(question: &[u8], game: &LanGame, listen_port: u16) -> Option<Vec<u8>> {
    if question.len() != GAMES_QUESTION_LEN || &question[..5] != GAMES_ASK || question[9..].iter().any(|b| *b != 0) {
        return None;
    }
    if !game_ok(game) {
        return None;
    }
    let name: Vec<u8> = game.name.chars().map(u32::from).map(u8::try_from).collect::<Result<_, _>>().ok()?;
    let phase = match game.phase {
        LanPhase::Waiting => 0,
        LanPhase::Countdown => 1,
        LanPhase::Racing => 2,
    };
    let mut a = Vec::with_capacity(GAME_ANSWER_FIXED + name.len());
    a.extend_from_slice(GAMES_ANSWER);
    a.extend_from_slice(&question[5..9]);
    a.extend_from_slice(&listen_port.to_be_bytes());
    a.push(phase | if game.access == Access::Code { CODE_FLAG } else { 0 });
    a.push(mode_byte(game.mode));
    a.extend_from_slice(&game.track.to_be_bytes());
    a.push(game.racers);
    a.push(game.max_players);
    a.push(name.len() as u8);
    a.extend_from_slice(&name);
    (a.len() <= question.len()).then_some(a)
}

/// Reads a lobby answer to the query with `nonce` that came from `from`: the address to connect to and the game.
/// None for anything else: another tag or nonce, a length that does not match the name's, an unknown mode, phase or
/// flag, a port 0, a name the native font does not draw, more racers than places.
pub fn decode_game(answer: &[u8], nonce: [u8; 4], from: SocketAddr) -> Option<FoundGame> {
    if answer.len() < GAME_ANSWER_FIXED || answer.len() > GAME_ANSWER_MAX || &answer[..5] != GAMES_ANSWER {
        return None;
    }
    if answer[5..9] != nonce {
        return None;
    }
    let port = u16::from_be_bytes([answer[9], answer[10]]);
    let state = answer[11];
    if port == 0 || state & !(PHASE_MASK | CODE_FLAG) != 0 {
        return None;
    }
    let phase = match state & PHASE_MASK {
        0 => LanPhase::Waiting,
        1 => LanPhase::Countdown,
        2 => LanPhase::Racing,
        _ => return None,
    };
    let mode = mode_of(answer[12])?;
    let track = u32::from_be_bytes([answer[13], answer[14], answer[15], answer[16]]);
    let (racers, max_players, len) = (answer[17], answer[18], usize::from(answer[19]));
    if answer.len() != GAME_ANSWER_FIXED + len {
        return None;
    }
    let name: String = answer[GAME_ANSWER_FIXED..].iter().map(|b| char::from(*b)).collect();
    let access = if state & CODE_FLAG != 0 { Access::Code } else { Access::Open };
    let game = LanGame { name, mode, track, racers, max_players, phase, access };
    game_ok(&game).then(|| FoundGame { addr: SocketAddr::new(from.ip(), port), game, answer_ms: None })
}

/// Whether an address is one of a local network or this machine (IPv4 private ranges, link-local, loopback; IPv6
/// unique-local, link-local, loopback), and has a port: the only addresses a discovery answer goes to or is taken
/// from.
pub fn private_address(a: SocketAddr) -> bool {
    if a.port() == 0 {
        return false;
    }
    match a.ip() {
        IpAddr::V4(v) => v.is_private() || v.is_loopback() || v.is_link_local(),
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(m) => m.is_private() || m.is_loopback() || m.is_link_local(),
            None => v.is_loopback() || (v.segments()[0] & 0xFE00) == 0xFC00 || (v.segments()[0] & 0xFFC0) == 0xFE80,
        },
    }
}

/// How many discovery answers a host sends: per address a burst of [`AnswerLimiter::PER_SOURCE_BURST`] and one more
/// a second, in all [`AnswerLimiter::TOTAL_BURST`] and [`AnswerLimiter::TOTAL_PER_SEC`] a second; at most
/// [`AnswerLimiter::MAX_SOURCES`] addresses are remembered (a new one beyond that waits until an old one was quiet
/// for [`AnswerLimiter::FORGET_AFTER`]). A flood from one address gets its burst and then one answer a second; a
/// flood from many addresses gets the total. The clock is passed in, so the rules are tested without waiting.
pub struct AnswerLimiter {
    sources: HashMap<IpAddr, (f64, Instant)>,
    total: (f64, Instant),
}

impl AnswerLimiter {
    pub const PER_SOURCE_BURST: f64 = 4.0;
    pub const PER_SOURCE_PER_SEC: f64 = 1.0;
    pub const TOTAL_BURST: f64 = 32.0;
    pub const TOTAL_PER_SEC: f64 = 16.0;
    pub const MAX_SOURCES: usize = 64;
    pub const FORGET_AFTER: Duration = Duration::from_secs(10);

    pub fn new(now: Instant) -> Self {
        Self { sources: HashMap::new(), total: (Self::TOTAL_BURST, now) }
    }

    fn refill(b: &mut (f64, Instant), cap: f64, rate: f64, now: Instant) {
        let dt = now.saturating_duration_since(b.1).as_secs_f64();
        b.0 = (b.0 + dt * rate).min(cap);
        b.1 = now;
    }

    /// Whether a question from `from` may be answered now (and counts it when so). Not for a non-private address.
    pub fn allow(&mut self, from: SocketAddr, now: Instant) -> bool {
        if !private_address(from) {
            return false;
        }
        let ip = from.ip();
        if !self.sources.contains_key(&ip) && self.sources.len() >= Self::MAX_SOURCES {
            self.sources.retain(|_, (_, t)| now.saturating_duration_since(*t) < Self::FORGET_AFTER);
            if self.sources.len() >= Self::MAX_SOURCES {
                return false;
            }
        }
        Self::refill(&mut self.total, Self::TOTAL_BURST, Self::TOTAL_PER_SEC, now);
        let src = self.sources.entry(ip).or_insert((Self::PER_SOURCE_BURST, now));
        Self::refill(src, Self::PER_SOURCE_BURST, Self::PER_SOURCE_PER_SEC, now);
        if src.0 < 1.0 || self.total.0 < 1.0 {
            return false;
        }
        src.0 -= 1.0;
        self.total.0 -= 1.0;
        true
    }

    /// Addresses remembered now.
    pub fn sources(&self) -> usize {
        self.sources.len()
    }
}

/// The largest datagram a discovery socket reads: one byte more than the longest question, so a longer datagram is
/// seen as longer (and not answered) instead of being cut to a question's size.
pub const READ_LEN: usize = GAMES_QUESTION_LEN + 1;

/// What a host answers to one datagram, if anything: the room-part answer for its room, the lobby answer when it
/// hosts a lobby game. `limiter` decides last (an unanswerable datagram does not use up an address's allowance).
pub fn answer(
    datagram: &[u8],
    from: SocketAddr,
    room: RoomId,
    game: Option<&LanGame>,
    listen_port: u16,
    limiter: &mut AnswerLimiter,
    now: Instant,
) -> Option<Vec<u8>> {
    if datagram.len() >= READ_LEN || !private_address(from) {
        return None;
    }
    let a = answer_for(datagram, room, listen_port).or_else(|| answer_games(datagram, game?, listen_port))?;
    debug_assert!(a.len() <= datagram.len());
    limiter.allow(from, now).then_some(a)
}

/// Opens the socket a host answers discovery questions on (UDP `port` on every IPv4 address; 0: any free port).
/// Counted by [`crate::network_attempts`].
pub fn bind_answering(port: u16) -> std::io::Result<UdpSocket> {
    crate::note_attempt();
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))
}

/// Asks the local network (and this machine) once for the lobby games on `port` and collects the answers for `wait`.
/// One question goes to the broadcast address and to this machine; answers from non-private addresses, answers that
/// fail [`decode_game`], and a second answer from the same address and port are dropped; at most
/// [`MAX_FOUND_GAMES`] are kept. Opens one socket, counted by [`crate::network_attempts`]. The caller drops games
/// whose track its own game data does not have.
pub fn find_games(port: u16, wait: Duration) -> Result<Vec<FoundGame>, NetError> {
    crate::note_attempt();
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_broadcast(true)?;
    let mut nonce = [0u8; 4];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    let q = games_question(nonce);
    for to in question_targets() {
        let _ = s.send_to(&q, SocketAddr::new(IpAddr::V4(to), port));
    }
    let asked = Instant::now();
    let end = asked + wait;
    let mut found: Vec<FoundGame> = Vec::new();
    let mut buf = [0u8; READ_LEN];
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        s.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let (n, from) = match s.recv_from(&mut buf) {
            Ok(x) => x,
            // A refused send to this machine comes back as an error on Linux: not the end of the wait.
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => continue,
            Err(e) if oversized(&e) => continue,
            Err(_) => break,
        };
        if !private_address(from) {
            continue;
        }
        if let Some(mut g) = decode_game(&buf[..n], nonce, from)
            && !found.iter().any(|f| f.addr == g.addr)
            && found.len() < MAX_FOUND_GAMES
        {
            g.answer_ms = Some(u32::try_from(asked.elapsed().as_millis()).unwrap_or(u32::MAX));
            found.push(g);
        }
    }
    // A host on this machine answers the question to this machine (from loopback) and each network's broadcast (from
    // this machine's address there): the same game several times. One answer stays, a network address before loopback.
    // Another computer's answers are never folded: an address of this machine is one a socket can be bound to.
    let this_machine = |f: &FoundGame| UdpSocket::bind((f.addr.ip(), 0)).is_ok();
    let dup = |f: &FoundGame| {
        let same = |o: &FoundGame| o.addr.port() == f.addr.port() && o.game == f.game;
        if !found.iter().any(|o| o.addr.ip().is_loopback() && same(o)) {
            return false;
        }
        let first = found.iter().find(|o| !o.addr.ip().is_loopback() && same(o) && this_machine(o));
        match first {
            Some(o) => o.addr != f.addr && this_machine(f),
            None => f.addr.ip().is_loopback() && found.iter().any(|o| !o.addr.ip().is_loopback() && same(o)),
        }
    };
    let keep: Vec<bool> = found.iter().map(|f| !dup(f)).collect();
    let mut k = keep.into_iter();
    found.retain(|_| k.next().unwrap_or(true));
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every network's own broadcast address is asked besides the limited one (#754): never loopback, never a /32, and
    /// the list has no repeats.
    #[test]
    fn a_question_goes_to_every_networks_broadcast_address() {
        let to = question_targets();
        eprintln!("question targets: {to:?}");
        assert_eq!(to[..2], [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST]);
        for (i, b) in to.iter().enumerate() {
            assert!(!to[..i].contains(b), "{b} twice");
            if i >= 2 {
                assert!(!b.is_loopback() && !b.is_unspecified() && *b != Ipv4Addr::BROADCAST, "{b}");
                assert_eq!(u32::from(*b) & 1, 1, "{b} is a broadcast address of a network that holds hosts");
            }
        }
    }

    /// The shared list: broadcast of each network, no loopback, no /0, no /32, no repeats, odd masks ignored.
    #[test]
    fn broadcast_addresses_come_from_address_and_prefix() {
        let ip = |a, b, c, d| Ipv4Addr::new(a, b, c, d);
        assert_eq!(broadcast_of(ip(192, 168, 1, 23), 24), Some(ip(192, 168, 1, 255)));
        assert_eq!(broadcast_of(ip(10, 1, 2, 3), 8), Some(ip(10, 255, 255, 255)));
        assert_eq!(broadcast_of(ip(172, 16, 5, 9), 20), Some(ip(172, 16, 15, 255)));
        assert_eq!(broadcast_of(ip(192, 168, 1, 4), 31), Some(ip(192, 168, 1, 5)));
        assert_eq!(broadcast_of(ip(192, 168, 1, 4), 32), None);
        assert_eq!(broadcast_of(ip(192, 168, 1, 4), 0), None);
        let got = broadcasts_of([
            (ip(127, 0, 0, 1), 8),
            (ip(0, 0, 0, 0), 24),
            (ip(192, 168, 1, 23), 24),
            (ip(192, 168, 1, 77), 24),
            (ip(10, 8, 0, 2), 32),
            (ip(10, 1, 2, 3), 16),
        ]);
        assert_eq!(got, [ip(192, 168, 1, 255), ip(10, 1, 255, 255)]);
    }

    #[test]
    fn a_netmask_becomes_a_prefix_length() {
        assert_eq!(prefix_of_mask(0xFFFF_FF00), Some(24));
        assert_eq!(prefix_of_mask(0xFFFF_F000), Some(20));
        assert_eq!(prefix_of_mask(u32::MAX), Some(32));
        assert_eq!(prefix_of_mask(0), Some(0));
        assert_eq!(prefix_of_mask(0xFF00_FF00), None);
    }

    #[test]
    fn only_a_question_is_answered_and_the_answer_is_not_longer() {
        let room = RoomId::from_bits(0xA_BCDE);
        let q = [b"OBJ?2".as_slice(), &[1, 2, 3, 4], &[0x0A, 0xBC, 0xDE]].concat();
        let a = answer_for(&q, room, 27020).unwrap();
        assert!(a.len() <= q.len());
        assert_eq!(&a[5..9], &[1, 2, 3, 4]);
        assert_eq!(u16::from_be_bytes([a[9], a[10]]), 27020);
        assert!(answer_for(&q, RoomId::from_bits(0xA_BCDF), 1).is_none(), "another room's host stays quiet");
        assert!(answer_for(b"hello", room, 1).is_none() && answer_for(&[0; 12], room, 1).is_none());
    }

    fn game() -> LanGame {
        LanGame {
            name: "Night Run".into(),
            mode: RaceMode::Circuit,
            track: 4021,
            racers: 3,
            max_players: 4,
            phase: LanPhase::Waiting,
            access: Access::Open,
        }
    }

    fn lan(last: u8) -> SocketAddr {
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, last)), 40000)
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        /// Up to `max - 1` random bytes.
        fn bytes(&mut self, max: u64) -> Vec<u8> {
            let n = self.next() % max;
            (0..n).map(|_| self.next() as u8).collect()
        }
    }

    #[test]
    fn the_lobby_answer_is_never_larger_than_the_question_and_reads_back() {
        let q = games_question([9, 8, 7, 6]);
        assert_eq!(q.len(), GAMES_QUESTION_LEN);
        // The longest answer: a full name of two-byte characters in UTF-8 (one byte each on the wire), every flag.
        let mut g = game();
        g.name = "\u{FF}".repeat(ob_net_proto::limits::GAME_NAME_CHARS);
        g.access = Access::Code;
        g.phase = LanPhase::Racing;
        g.racers = 8;
        g.max_players = 8;
        g.track = u32::MAX;
        let a = answer_games(&q, &g, 27020).expect("answered");
        assert_eq!(a.len(), GAME_ANSWER_MAX);
        assert!(a.len() <= q.len(), "{} > {}", a.len(), q.len());
        let f = decode_game(&a, [9, 8, 7, 6], lan(5)).expect("reads back");
        assert_eq!(f.game, g);
        assert_eq!(f.addr, SocketAddr::new(lan(5).ip(), 27020));
        // Every mode and phase reads back, and every answer stays within its question.
        for m in (0..6).map(|b| mode_of(b).unwrap()) {
            for p in [LanPhase::Waiting, LanPhase::Countdown, LanPhase::Racing] {
                let g = LanGame { mode: m, phase: p, ..game() };
                let a = answer_games(&q, &g, 1).unwrap();
                assert!(a.len() <= q.len());
                assert_eq!(decode_game(&a, [9, 8, 7, 6], lan(1)).unwrap().game, g);
            }
        }
        // The other nonce is not this query's answer.
        assert!(decode_game(&a, [9, 8, 7, 5], lan(5)).is_none());
    }

    #[test]
    fn only_a_fixed_size_lobby_query_is_answered() {
        let q = games_question([1, 2, 3, 4]);
        let g = game();
        for n in 0..q.len() {
            assert!(answer_games(&q[..n], &g, 1).is_none(), "a truncated query of {n} bytes");
        }
        for extra in [1usize, 2, 100, 1400, 65_000] {
            let mut big = q.to_vec();
            big.resize(q.len() + extra, 0);
            assert!(answer_games(&big, &g, 1).is_none(), "an oversized query (+{extra})");
        }
        let mut pad = q;
        pad[40] = 1;
        assert!(answer_games(&pad, &g, 1).is_none(), "padding must be zero");
        let mut tag = q;
        tag[3] = b'!';
        assert!(answer_games(&tag, &g, 1).is_none());
        // A game breaking the rules is not announced (a host's bug never sends what a receiver would drop).
        for bad in [
            LanGame { name: String::new(), ..game() },
            LanGame { name: " x".into(), ..game() },
            LanGame { name: "a\u{202E}b".into(), ..game() },
            LanGame { name: "a^b".into(), ..game() },
            LanGame { name: "x".repeat(25), ..game() },
            LanGame { racers: 5, ..game() },
            LanGame { racers: 0, ..game() },
            LanGame { max_players: 9, racers: 1, ..game() },
            LanGame { max_players: 1, racers: 1, ..game() },
        ] {
            assert!(answer_games(&q, &bad, 1).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn answers_go_to_private_addresses_only() {
        let q = games_question([0; 4]);
        let mut lim = AnswerLimiter::new(Instant::now());
        let now = Instant::now();
        let g = game();
        let private = [
            "10.1.2.3:5",
            "172.16.0.1:5",
            "172.31.255.1:5",
            "192.168.0.9:5",
            "127.0.0.1:5",
            "169.254.1.1:5",
            "[::1]:5",
            "[fd00::1]:5",
            "[fe80::1]:5",
            "[::ffff:192.168.1.1]:5",
        ];
        for ok in private {
            let a: SocketAddr = ok.parse().unwrap();
            assert!(private_address(a), "{ok}");
            assert!(answer(&q, a, RoomId::from_bits(1), Some(&g), 1, &mut lim, now).is_some(), "{ok}");
        }
        let public = [
            "8.8.8.8:5",
            "172.32.0.1:5",
            "100.64.0.1:5",
            "192.169.0.1:5",
            "255.255.255.255:5",
            "0.0.0.0:5",
            "[2001:db8::1]:5",
            "[::ffff:8.8.8.8]:5",
            "192.168.0.9:0",
        ];
        for no in public {
            let a: SocketAddr = no.parse().unwrap();
            assert!(!private_address(a), "{no}");
            assert!(answer(&q, a, RoomId::from_bits(1), Some(&g), 1, &mut lim, now).is_none(), "{no}");
        }
        // The room-part answer follows the same rule.
        let rq = [b"OBJ?2".as_slice(), &[1, 2, 3, 4], &[0x0A, 0xBC, 0xDE]].concat();
        let room = RoomId::from_bits(0xA_BCDE);
        assert!(answer(&rq, "8.8.8.8:5".parse().unwrap(), room, None, 1, &mut lim, now).is_none());
        assert!(answer(&rq, "10.0.0.2:5".parse().unwrap(), room, None, 1, &mut lim, now).is_some());
        // Without a lobby game the lobby query has no answer (a host answers only while it hosts one).
        assert!(answer(&q, "10.0.0.3:5".parse().unwrap(), room, None, 1, &mut lim, now).is_none());
    }

    #[test]
    fn a_flood_from_one_address_gets_its_burst_then_one_a_second() {
        let t0 = Instant::now();
        let mut lim = AnswerLimiter::new(t0);
        let q = games_question([5; 4]);
        let g = game();
        let room = RoomId::from_bits(1);
        let from = lan(7);
        let sent = (0..10_000).filter(|_| answer(&q, from, room, Some(&g), 1, &mut lim, t0).is_some()).count();
        assert_eq!(sent, AnswerLimiter::PER_SOURCE_BURST as usize);
        // A second later: one more, and the room-part question shares the allowance.
        let t1 = t0 + Duration::from_secs(1);
        let rq = [b"OBJ?2".as_slice(), &[1, 2, 3, 4], &[0, 0, 1]].concat();
        let more = (0..1000).filter(|_| answer(&rq, from, room, Some(&g), 1, &mut lim, t1).is_some()).count();
        assert_eq!(more, 1);
        // Other addresses are not starved by it.
        assert!(answer(&q, lan(8), room, Some(&g), 1, &mut lim, t1).is_some());
        // Rubbish from an address does not use its allowance up.
        let t2 = t1 + Duration::from_secs(60);
        for n in 0..2000 {
            let _ = answer(&vec![0u8; n % 200], lan(9), room, Some(&g), 1, &mut lim, t2);
        }
        assert!(answer(&q, lan(9), room, Some(&g), 1, &mut lim, t2).is_some());
    }

    #[test]
    fn a_flood_from_many_addresses_is_capped_in_all_and_in_memory() {
        let t0 = Instant::now();
        let mut lim = AnswerLimiter::new(t0);
        let q = games_question([5; 4]);
        let g = game();
        let room = RoomId::from_bits(1);
        let mut sent = 0;
        for i in 0..100_000u32 {
            let from = SocketAddr::new(IpAddr::V4(Ipv4Addr::from(0x0A00_0000 | i)), 1000);
            sent += usize::from(answer(&q, from, room, Some(&g), 1, &mut lim, t0).is_some());
        }
        assert_eq!(sent, AnswerLimiter::TOTAL_BURST as usize);
        assert!(lim.sources() <= AnswerLimiter::MAX_SOURCES);
        // Ten seconds on: the old addresses are forgotten and the total refilled to its burst.
        let t1 = t0 + Duration::from_secs(11);
        let mut later = 0;
        for i in 200_000..300_000u32 {
            let from = SocketAddr::new(IpAddr::V4(Ipv4Addr::from(0x0A00_0000 | i)), 1000);
            later += usize::from(answer(&q, from, room, Some(&g), 1, &mut lim, t1).is_some());
        }
        assert_eq!(later, AnswerLimiter::TOTAL_BURST as usize);
        assert!(lim.sources() <= AnswerLimiter::MAX_SOURCES);
    }

    #[test]
    fn fuzz_the_announce_path() {
        let mut r = Rng(0x7443_1EAF_0001);
        let nonce = [3, 1, 4, 1];
        let q = games_question(nonce);
        let accented = LanGame { name: "\u{E9}t\u{E9}".into(), access: Access::Code, ..game() };
        let valid = answer_games(&q, &accented, 27020).unwrap();
        let room = RoomId::from_bits(0x12345);
        let g = game();
        let mut lim = AnswerLimiter::new(Instant::now());
        let now = Instant::now();
        let mut decoded = 0;
        for i in 0..200_000 {
            // Answers: random bytes, the valid answer mutated, cut and lengthened.
            let mut a = match i % 4 {
                0 => r.bytes(80),
                1 => {
                    let mut a = valid.clone();
                    for _ in 0..1 + r.next() % 3 {
                        let k = (r.next() as usize) % a.len();
                        a[k] = r.next() as u8;
                    }
                    a
                }
                2 => valid[..(r.next() as usize) % (valid.len() + 1)].to_vec(),
                _ => [valid.clone(), [vec![0u8], r.bytes(60)].concat()].concat(),
            };
            if i % 7 == 0 && a.len() >= 9 {
                a[..5].copy_from_slice(GAMES_ANSWER);
                a[5..9].copy_from_slice(&nonce);
            }
            if let Some(f) = decode_game(&a, nonce, lan(2)) {
                decoded += 1;
                assert!(game_ok(&f.game), "{f:?}");
                assert!(f.game.name.chars().all(ob_net_proto::remote_glyph));
                assert!(f.addr.port() != 0 && f.game.racers <= f.game.max_players && f.game.max_players <= 8);
                // What decodes encodes to the same bytes.
                let back = answer_games(&q, &f.game, f.addr.port()).unwrap();
                assert_eq!(back, a);
            }
            // Questions: random, mutated and cut; whatever is answered is no larger than the datagram.
            let d = match i % 3 {
                0 => r.bytes(130),
                1 => {
                    let mut d = q.to_vec();
                    let k = (r.next() as usize) % d.len();
                    d[k] = r.next() as u8;
                    d
                }
                _ => q[..(r.next() as usize) % (q.len() + 1)].to_vec(),
            };
            let from = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(10, 0, (i >> 8) as u8, i as u8)), 9);
            if let Some(out) = answer(&d, from, room, Some(&g), 27020, &mut lim, now) {
                assert!(out.len() <= d.len());
            }
        }
        assert!(decoded > 0, "the fuzz reached the decoder's end");
    }
}
