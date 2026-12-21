//! `ob-server --relay`: the relay beside the meeting server (see [`ob_net::relay`] for the wire).
//!
//! Joiners that cannot reach a host directly open a channel here; the relay forwards the packets of a channel to the
//! room's host and back. It never opens what it forwards (it is QUIC with the room's secret proven inside it) and never
//! sees the secret. The rules, as a plain state machine with an explicit clock ([`RelayState`]; tests drive it):
//!
//! - **Who gets a channel**: an address that looked the room up at this server lately ([`Registry::may_relay`]), to that
//!   room's host only, and only while that host keeps in touch ([`RelayConfig::host_ttl`], its hello carries the
//!   registration token).
//! - **Caps**: channels per address, per room and in all; bytes per second per channel and direction (sized for a
//!   room's position updates, [`RelayConfig::channel_bytes_per_sec`]); a channel idle for [`RelayConfig::idle`] ends.
//! - **No amplification**: every control request is the same fixed length and no answer is longer; an address that has not
//!   sent back its cookie only ever gets the cookie (shorter than the request), never a channel, and a packet that is not
//!   a request from a known address gets no answer at all.

use crate::rendezvous::Registry;
use ob_net::relay::{COOKIE_LEN, MIN_CONTROL, Msg, Why, cookie_for};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Duration;

/// The relay's limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RelayConfig {
    /// Channels open in all.
    pub max_channels: usize,
    /// Channels one address may hold.
    pub max_per_address: usize,
    /// Channels to one room (its players, with room for a reconnect).
    pub max_per_room: usize,
    /// Bytes per second one channel may carry, each direction, and the burst it may save up. The default fits a full
    /// room's position updates (8 players, 60 packets a second, under 100 bytes each: about 48 kB/s) with room to spare.
    pub channel_bytes_per_sec: u32,
    pub channel_burst: u32,
    /// A channel with no traffic for this long ends.
    pub idle: Duration,
    /// A host the relay has not heard from for this long is forgotten.
    pub host_ttl: Duration,
}

impl Default for RelayConfig {
    fn default() -> Self {
        Self {
            max_channels: 1024,
            max_per_address: 8,
            max_per_room: 16,
            channel_bytes_per_sec: 96 * 1024,
            channel_burst: 64 * 1024,
            idle: Duration::from_secs(30),
            host_ttl: Duration::from_secs(20),
        }
    }
}

struct Bucket {
    tokens: f64,
    at: u64,
}

impl Bucket {
    fn take(&mut self, bytes: usize, now_us: u64, per_sec: u32, burst: u32) -> bool {
        let per_us = per_sec as f64 / 1.0e6;
        self.tokens = (self.tokens + now_us.saturating_sub(self.at) as f64 * per_us).min(burst as f64);
        self.at = now_us;
        if self.tokens >= bytes as f64 {
            self.tokens -= bytes as f64;
            true
        } else {
            false
        }
    }
}

struct Channel {
    room: u32,
    joiner: SocketAddr,
    last_us: u64,
    up: Bucket,
    down: Bucket,
}

struct Host {
    addr: SocketAddr,
    last_us: u64,
}

/// What the relay did, counted (tests and the log read it).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RelayStats {
    pub forwarded: u64,
    pub bytes: u64,
    pub dropped_rate: u64,
    pub refused: u64,
    pub challenged: u64,
    pub opened: u64,
    /// Channels ended for idleness or because the host or room went.
    pub ended: u64,
}

pub struct RelayState {
    cfg: RelayConfig,
    key: [u8; 32],
    channels: HashMap<u32, Channel>,
    by_joiner: HashMap<SocketAddr, u32>,
    hosts: HashMap<u32, Host>,
    next_id: u32,
    last_sweep_us: u64,
    pub stats: RelayStats,
}

type Out = Vec<(SocketAddr, Vec<u8>)>;

fn canonical(a: SocketAddr) -> SocketAddr {
    SocketAddr::new(a.ip().to_canonical(), a.port())
}

impl RelayState {
    pub fn new(cfg: RelayConfig) -> Self {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).expect("system randomness");
        Self::with_key(cfg, key)
    }

    pub fn with_key(cfg: RelayConfig, key: [u8; 32]) -> Self {
        Self {
            cfg,
            key,
            channels: HashMap::new(),
            by_joiner: HashMap::new(),
            hosts: HashMap::new(),
            next_id: 1,
            last_sweep_us: 0,
            stats: RelayStats::default(),
        }
    }

    pub fn channels(&self) -> usize {
        self.channels.len()
    }

    pub fn hosts(&self) -> usize {
        self.hosts.len()
    }

    /// Ends what has gone idle or lost its room.
    pub fn expire(&mut self, reg: &Registry, now_us: u64) {
        let idle = self.cfg.idle.as_micros() as u64;
        let ttl = self.cfg.host_ttl.as_micros() as u64;
        self.hosts.retain(|room, h| now_us.saturating_sub(h.last_us) < ttl && reg.has_room(*room, now_us));
        let hosts = &self.hosts;
        let by = &mut self.by_joiner;
        let ended = &mut self.stats.ended;
        self.channels.retain(|_, c| {
            let keep = now_us.saturating_sub(c.last_us) < idle && hosts.contains_key(&c.room);
            if !keep {
                by.remove(&c.joiner);
                *ended += 1;
            }
            keep
        });
    }

    fn refuse(&mut self, why: Why) -> Msg<'static> {
        self.stats.refused += 1;
        Msg::Refused(why)
    }

    /// Whether `data` is a control request (a channel's open, a host's hello) carrying `from`'s cookie: a request from
    /// an address that is proven to be the sender's, which a rule outside may count against it.
    pub fn is_proven_control(&self, from: SocketAddr, data: &[u8]) -> bool {
        let from = canonical(from);
        match Msg::decode(data) {
            Some(Msg::Open { cookie, .. } | Msg::HostHello { cookie, .. }) => cookie == cookie_for(&self.key, from),
            _ => false,
        }
    }

    /// Serves one datagram from `from`: the packets to send.
    pub fn handle(&mut self, reg: &mut Registry, from: SocketAddr, data: &[u8], now_us: u64) -> Out {
        let from = canonical(from);
        if now_us.saturating_sub(self.last_sweep_us) > 1_000_000 {
            self.last_sweep_us = now_us;
            self.expire(reg, now_us);
        }
        let Some(msg) = Msg::decode(data) else { return Vec::new() };
        let reply = |m: Msg| -> Out {
            let bytes = m.encode();
            // The one rule that holds for every answer: never longer than the request it answers.
            debug_assert!(bytes.len() <= data.len());
            if bytes.len() > data.len() { Vec::new() } else { vec![(from, bytes)] }
        };
        match msg {
            Msg::Data { channel, payload } => self.data(from, channel, payload, data.len(), now_us),
            Msg::Open { room, cookie } => {
                if cookie != cookie_for(&self.key, from) {
                    self.stats.challenged += 1;
                    return reply(Msg::Challenge { cookie: cookie_for(&self.key, from) });
                }
                let room = room.bits();
                if !reg.may_relay(from.ip(), room, now_us) {
                    let m = self.refuse(Why::NotLookedUp);
                    return reply(m);
                }
                // The same joiner asking again (its answer was lost) gets the channel it has.
                if let Some(id) = self.by_joiner.get(&from).copied() {
                    if self.channels.get(&id).is_some_and(|c| c.room == room) {
                        if let Some(c) = self.channels.get_mut(&id) {
                            c.last_us = now_us;
                        }
                        return reply(Msg::Opened { channel: id });
                    }
                    self.close_channel(id);
                }
                if !self
                    .hosts
                    .get(&room)
                    .is_some_and(|h| now_us.saturating_sub(h.last_us) < self.cfg.host_ttl.as_micros() as u64)
                {
                    let m = self.refuse(Why::NoHost);
                    return reply(m);
                }
                let per_addr = self.channels.values().filter(|c| c.joiner.ip() == from.ip()).count();
                let per_room = self.channels.values().filter(|c| c.room == room).count();
                if self.channels.len() >= self.cfg.max_channels
                    || per_addr >= self.cfg.max_per_address
                    || per_room >= self.cfg.max_per_room
                {
                    let m = self.refuse(Why::Full);
                    return reply(m);
                }
                let id = loop {
                    let i = self.next_id;
                    self.next_id = self.next_id.wrapping_add(1).max(1);
                    if !self.channels.contains_key(&i) {
                        break i;
                    }
                };
                let full = |at| Bucket { tokens: self.cfg.channel_burst as f64, at };
                self.channels
                    .insert(id, Channel { room, joiner: from, last_us: now_us, up: full(now_us), down: full(now_us) });
                self.by_joiner.insert(from, id);
                self.stats.opened += 1;
                reply(Msg::Opened { channel: id })
            }
            Msg::HostHello { room, token, cookie } => {
                if cookie != cookie_for(&self.key, from) {
                    self.stats.challenged += 1;
                    return reply(Msg::Challenge { cookie: cookie_for(&self.key, from) });
                }
                if !reg.token_ok(room.bits(), &token, now_us) {
                    let m = self.refuse(Why::BadToken);
                    return reply(m);
                }
                self.hosts.insert(room.bits(), Host { addr: from, last_us: now_us });
                reply(Msg::HostOk)
            }
            // Answers are not requests.
            _ => Vec::new(),
        }
    }

    fn close_channel(&mut self, id: u32) {
        if let Some(c) = self.channels.remove(&id) {
            self.by_joiner.remove(&c.joiner);
        }
    }

    fn data(&mut self, from: SocketAddr, channel: u32, payload: &[u8], wire_len: usize, now_us: u64) -> Out {
        let (per_sec, burst) = (self.cfg.channel_bytes_per_sec, self.cfg.channel_burst);
        let Some(c) = self.channels.get_mut(&channel) else { return Vec::new() };
        let dest = if c.joiner == from {
            // Joiner to host.
            let Some(h) = self.hosts.get(&c.room) else { return Vec::new() };
            if !c.up.take(wire_len, now_us, per_sec, burst) {
                self.stats.dropped_rate += 1;
                return Vec::new();
            }
            h.addr
        } else if self.hosts.get(&c.room).is_some_and(|h| h.addr == from) {
            if !c.down.take(wire_len, now_us, per_sec, burst) {
                self.stats.dropped_rate += 1;
                return Vec::new();
            }
            c.joiner
        } else {
            return Vec::new();
        };
        c.last_us = now_us;
        self.stats.forwarded += 1;
        self.stats.bytes += wire_len as u64;
        vec![(dest, Msg::Data { channel, payload }.encode())]
    }
}

const _: () = assert!(COOKIE_LEN + 1 <= MIN_CONTROL);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rendezvous::{Registry, RvConfig};
    use ob_net::pake::RoomId;
    use ob_net::relay::MAX_PAYLOAD;
    use ob_net::rendezvous::{Mode, RegisterRequest};

    const SEC: u64 = 1_000_000;
    const KEY: [u8; 32] = [3; 32];

    fn relaxed() -> RvConfig {
        RvConfig { lookup_burst: 10_000, lookups_per_minute: 600_000, ..RvConfig::default() }
    }

    struct World {
        reg: Registry,
        rl: RelayState,
        room: RoomId,
        token: [u8; 16],
        now: u64,
        host: SocketAddr,
    }

    fn world(cfg: RelayConfig) -> World {
        let mut reg = Registry::new(relaxed());
        let host: SocketAddr = "203.0.113.9:4000".parse().unwrap();
        let g = reg
            .register(
                1,
                host,
                RegisterRequest { mode: Mode::New, room: RoomId::from_bits(77), fingerprint: [0; 16], token: [0; 16] },
                0,
            )
            .unwrap();
        World { reg, rl: RelayState::with_key(cfg, KEY), room: g.reply.room, token: g.reply.token, now: 0, host }
    }

    fn a(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    impl World {
        fn send(&mut self, from: SocketAddr, m: &[u8]) -> Vec<(SocketAddr, Vec<u8>)> {
            self.rl.handle(&mut self.reg, from, m, self.now)
        }

        /// The cookie round trip, returning the answer to the proven request.
        fn proven(&mut self, from: SocketAddr, req: impl Fn([u8; 16]) -> Vec<u8>) -> Vec<u8> {
            let first = self.send(from, &req([0; 16]));
            assert_eq!(first.len(), 1);
            let Some(Msg::Challenge { cookie }) = Msg::decode(&first[0].1) else { panic!("no challenge") };
            let second = self.send(from, &req(cookie));
            assert_eq!(second.len(), 1, "no answer to the proven request");
            assert_eq!(second[0].0, from);
            second[0].1.clone()
        }

        fn hello(&mut self) {
            let (room, token) = (self.room, self.token);
            let host = self.host;
            let r = self.proven(host, |cookie| Msg::HostHello { room, token, cookie }.encode());
            assert_eq!(Msg::decode(&r), Some(Msg::HostOk));
        }

        fn look(&mut self, ip: &str) {
            let ip: std::net::IpAddr = ip.parse().unwrap();
            assert!(self.reg.lookup(ip, self.room, self.now).unwrap().is_some());
        }

        fn open(&mut self, from: SocketAddr) -> Result<u32, Why> {
            let room = self.room;
            match Msg::decode(&self.proven(from, |cookie| Msg::Open { room, cookie }.encode())).unwrap() {
                Msg::Opened { channel } => Ok(channel),
                Msg::Refused(w) => Err(w),
                m => panic!("{m:?}"),
            }
        }
    }

    #[test]
    fn a_joiner_that_looked_the_room_up_gets_a_channel_and_packets_pass_both_ways() {
        let mut w = world(RelayConfig::default());
        w.hello();
        w.look("198.51.100.1");
        let j = a("198.51.100.1:5000");
        let ch = w.open(j).unwrap();
        // Asking again (the answer was lost) gives the same channel.
        assert_eq!(w.open(j).unwrap(), ch);
        assert_eq!(w.rl.channels(), 1);
        let up = Msg::Data { channel: ch, payload: b"hello host" }.encode();
        assert_eq!(w.send(j, &up), vec![(w.host, up.clone())]);
        let down = Msg::Data { channel: ch, payload: b"hello joiner" }.encode();
        let host = w.host;
        assert_eq!(w.send(host, &down), vec![(j, down.clone())]);
        // A third party writing to the channel gets nothing through and no answer.
        assert!(w.send(a("192.0.2.77:1"), &up).is_empty());
        assert!(w.send(a("198.51.100.1:5001"), &up).is_empty());
        assert_eq!(w.rl.stats.forwarded, 2);
    }

    #[test]
    fn a_joiner_that_did_not_look_up_the_room_gets_no_channel() {
        let mut w = world(RelayConfig::default());
        w.hello();
        assert_eq!(w.open(a("198.51.100.1:5000")), Err(Why::NotLookedUp));
        // Another address's lookup does not count.
        w.look("198.51.100.2");
        assert_eq!(w.open(a("198.51.100.1:5000")), Err(Why::NotLookedUp));
        assert_eq!(w.rl.channels(), 0);
        // A lookup is good for a while only.
        w.look("198.51.100.1");
        w.now += 121 * SEC;
        w.hello();
        assert_eq!(w.open(a("198.51.100.1:5000")), Err(Why::NotLookedUp));
    }

    #[test]
    fn a_channel_goes_only_to_the_rooms_host() {
        let mut w = world(RelayConfig::default());
        // No host hello yet: nobody to relay to.
        w.look("198.51.100.1");
        assert_eq!(w.open(a("198.51.100.1:5000")), Err(Why::NoHost));
        // A hello with a wrong token is refused and registers nothing.
        let (room, host) = (w.room, w.host);
        let bad = w.proven(host, |cookie| Msg::HostHello { room, token: [9; 16], cookie }.encode());
        assert_eq!(Msg::decode(&bad), Some(Msg::Refused(Why::BadToken)));
        assert_eq!(w.rl.hosts(), 0);
        // A hello for a room nobody registered is refused too.
        let r = w.proven(host, |cookie| Msg::HostHello { room: RoomId::from_bits(5), token: [0; 16], cookie }.encode());
        assert_eq!(Msg::decode(&r), Some(Msg::Refused(Why::BadToken)));
        w.hello();
        let ch = w.open(a("198.51.100.1:5000")).unwrap();
        // Packets of that channel from anybody but the host's address do not reach the joiner.
        let stray = Msg::Data { channel: ch, payload: b"x" }.encode();
        assert!(w.send(a("192.0.2.5:4000"), &stray).is_empty());
    }

    #[test]
    fn nobody_gets_an_answer_larger_than_what_it_sent_and_a_spoofed_address_gets_no_channel() {
        let mut w = world(RelayConfig::default());
        w.hello();
        w.look("198.51.100.1");
        let victim = a("198.51.100.1:5000");
        let room = w.room;
        // An Open with no or a wrong cookie (a spoofed source address cannot have the right one) is answered with the
        // cookie only, never more bytes than came in, and opens nothing.
        for cookie in [[0u8; 16], [1; 16]] {
            let req = Msg::Open { room, cookie }.encode();
            let ans = w.send(victim, &req);
            assert_eq!(ans.len(), 1);
            assert!(ans[0].1.len() <= req.len(), "answer {} > request {}", ans[0].1.len(), req.len());
            assert!(matches!(Msg::decode(&ans[0].1), Some(Msg::Challenge { .. })));
        }
        assert_eq!(w.rl.channels(), 0);
        // The cookie of another address is no use.
        let Some(Msg::Challenge { cookie }) =
            Msg::decode(&w.send(a("192.0.2.1:1"), &Msg::Open { room, cookie: [0; 16] }.encode())[0].1)
        else {
            panic!()
        };
        let ans = w.send(victim, &Msg::Open { room, cookie }.encode());
        assert!(matches!(Msg::decode(&ans[0].1), Some(Msg::Challenge { .. })));
        assert_eq!(w.rl.channels(), 0);
        // Same for a host hello.
        let req = Msg::HostHello { room, token: w.token, cookie: [0; 16] }.encode();
        let ans = w.send(a("192.0.2.9:9"), &req);
        assert!(ans[0].1.len() <= req.len() && matches!(Msg::decode(&ans[0].1), Some(Msg::Challenge { .. })));
        // Anything that is not a whole request gets no answer at all: short ones (the length is the guard), junk, data
        // on no channel, answers sent as requests.
        let full = Msg::Open { room, cookie: [0; 16] }.encode();
        for n in 0..full.len() {
            assert!(w.send(victim, &full[..n]).is_empty(), "answered {n} bytes");
        }
        let mut long = full.clone();
        long.push(0);
        assert!(w.send(victim, &long).is_empty());
        assert!(w.send(victim, &Msg::Data { channel: 99, payload: b"x" }.encode()).is_empty());
        assert!(w.send(victim, &Msg::Opened { channel: 1 }.encode()).is_empty());
        assert!(w.send(victim, &[0xc0, 1, 2, 3]).is_empty());
        // Whatever the relay ever sends in answer to a control message is no longer than that message: sweep every
        // control type with and without a cookie.
        let cookie = cookie_for(&KEY, victim);
        for req in [
            Msg::Open { room, cookie: [0; 16] },
            Msg::Open { room, cookie },
            Msg::Open { room: RoomId::from_bits(1), cookie },
            Msg::HostHello { room, token: [0; 16], cookie: [0; 16] },
            Msg::HostHello { room, token: w.token, cookie },
        ] {
            let bytes = req.encode();
            for (_, out) in w.send(victim, &bytes) {
                assert!(out.len() <= bytes.len());
            }
        }
    }

    #[test]
    fn channels_per_address_per_room_and_in_all_are_capped() {
        let cfg = RelayConfig { max_per_address: 3, max_per_room: 5, max_channels: 6, ..RelayConfig::default() };
        let mut w = world(cfg);
        w.hello();
        for ip in ["198.51.100.1", "198.51.100.2", "198.51.100.3"] {
            w.look(ip);
        }
        // Three per address (different ports of one address count together).
        for p in 0..3 {
            w.open(a(&format!("198.51.100.1:{}", 5000 + p))).unwrap();
        }
        assert_eq!(w.open(a("198.51.100.1:6000")), Err(Why::Full));
        // Five per room: two more from another address, then the room is full.
        w.open(a("198.51.100.2:5000")).unwrap();
        w.open(a("198.51.100.2:5001")).unwrap();
        assert_eq!(w.open(a("198.51.100.3:5000")), Err(Why::Full));
        assert_eq!(w.rl.channels(), 5);
        // In all: a second room's channels fill the rest.
        let mut w2 =
            world(RelayConfig { max_per_room: 100, max_per_address: 100, max_channels: 4, ..RelayConfig::default() });
        w2.hello();
        w2.look("198.51.100.1");
        for p in 0..4 {
            w2.open(a(&format!("198.51.100.1:{}", 5000 + p))).unwrap();
        }
        assert_eq!(w2.open(a("198.51.100.1:7000")), Err(Why::Full));
        // A refused open leaves nothing behind; room for a new one once a channel goes.
        w2.now += 31 * SEC;
        w2.hello();
        w2.look("198.51.100.1");
        assert!(w2.open(a("198.51.100.1:7000")).is_ok());
    }

    #[test]
    fn a_channel_carries_a_capped_number_of_bytes_a_second_each_way() {
        let cfg = RelayConfig { channel_bytes_per_sec: 10_000, channel_burst: 5_000, ..RelayConfig::default() };
        let mut w = world(cfg);
        w.hello();
        w.look("198.51.100.1");
        let (j, host) = (a("198.51.100.1:5000"), w.host);
        let ch = w.open(j).unwrap();
        let pkt = Msg::Data { channel: ch, payload: &[0u8; 995] }.encode(); // 1000 bytes on the wire
        let passed = |w: &mut World, from: SocketAddr| (0..20).filter(|_| !w.send(from, &pkt).is_empty()).count();
        // The burst (5 packets), then nothing until time passes; the other direction has a bucket of its own.
        assert_eq!(passed(&mut w, j), 5);
        assert_eq!(passed(&mut w, host), 5);
        assert!(w.rl.stats.dropped_rate >= 30);
        w.now += SEC / 2; // 5 000 bytes more
        assert_eq!(passed(&mut w, j), 5);
        // Sustained: 10 packets a second pass, the rest do not.
        let before = w.rl.stats.forwarded;
        for _ in 0..100 {
            w.now += SEC / 50; // 50 packets a second
            let _ = w.send(j, &pkt);
        }
        let got = w.rl.stats.forwarded - before;
        assert!((18..=22).contains(&got), "{got} packets in 2 s at 10 000 bytes/s");
        // The default holds a full room's position updates: 8 players, 60 a second, 100 bytes.
        let mut w = world(RelayConfig::default());
        w.hello();
        w.look("198.51.100.1");
        let ch = w.open(j).unwrap();
        let pose = Msg::Data { channel: ch, payload: &[0u8; 95] }.encode();
        let host = w.host;
        for _ in 0..600 {
            w.now += SEC / 60;
            for _ in 0..8 {
                assert!(!w.send(host, &pose).is_empty(), "a room's updates were limited");
            }
        }
        assert_eq!(w.rl.stats.dropped_rate, 0);
        // A packet over the size limit is not a message at all.
        assert!(w.send(j, &Msg::Data { channel: ch, payload: &[0u8; MAX_PAYLOAD + 1] }.encode()).is_empty());
    }

    #[test]
    fn idle_channels_hosts_and_gone_rooms_expire() {
        let mut w = world(RelayConfig::default());
        w.hello();
        w.look("198.51.100.1");
        let (j, host) = (a("198.51.100.1:5000"), w.host);
        let ch = w.open(j).unwrap();
        let pkt = Msg::Data { channel: ch, payload: b"x" }.encode();
        // Traffic keeps it alive past the idle time.
        for _ in 0..4 {
            w.now += 15 * SEC;
            w.hello();
            assert!(!w.send(j, &pkt).is_empty());
        }
        assert_eq!(w.rl.channels(), 1);
        // Silence ends it (the host keeps saying hello).
        w.now += 31 * SEC;
        w.hello();
        assert_eq!(w.rl.channels(), 0);
        assert!(w.send(j, &pkt).is_empty());
        assert!(w.send(host, &pkt).is_empty());
        // A host that falls silent is forgotten, and its channels with it.
        w.look("198.51.100.1");
        let ch = w.open(j).unwrap();
        let pkt = Msg::Data { channel: ch, payload: b"x" }.encode();
        w.now += 21 * SEC;
        assert!(w.send(j, &pkt).is_empty(), "relayed to a host that stopped saying hello");
        w.now += 2 * SEC;
        let _ = w.send(j, &pkt);
        assert_eq!(w.rl.hosts(), 0);
        assert_eq!(w.rl.channels(), 0);
        // The room part ending at the meeting server (its host left) ends the host and channels too.
        w.hello();
        w.look("198.51.100.1");
        w.open(j).unwrap();
        w.reg.connection_closed(1);
        w.now += 2 * SEC;
        let _ = w.send(j, &pkt);
        assert_eq!((w.rl.hosts(), w.rl.channels()), (0, 0));
    }

    #[test]
    fn two_joiners_get_separate_channels_that_do_not_mix() {
        let mut w = world(RelayConfig::default());
        w.hello();
        w.look("198.51.100.1");
        let (j1, j2, host) = (a("198.51.100.1:5000"), a("198.51.100.1:5001"), w.host);
        let (c1, c2) = (w.open(j1).unwrap(), w.open(j2).unwrap());
        assert_ne!(c1, c2);
        let to2 = Msg::Data { channel: c2, payload: b"for two" }.encode();
        assert_eq!(w.send(host, &to2), vec![(j2, to2.clone())]);
        // Joiner 1 cannot write into joiner 2's channel.
        assert!(w.send(j1, &to2).is_empty());
    }
}
