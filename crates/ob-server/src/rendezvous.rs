//! `ob-server --rendezvous`: a meeting server with no rooms of its own.
//!
//! A host registers the room part of its code over the socket it listens on and keeps the connection; a joiner looks
//! the room part up and gets the host's address candidates and certificate fingerprint. The secret part of a room code
//! never reaches this server (the protocol has no field for it, `ob_net::rendezvous`), so it can neither join a room
//! nor pose as the host: a joiner proves the secret to whoever it connects to. Nothing is stored on disk but the
//! identity file; a room part ends when its host's connection does, and after 24 hours.
//!
//! - [`Registry`]: the rules as a plain state machine with an explicit clock (tests drive it directly).
//! - [`Rendezvous`]: the registry on QUIC.

use ob_net::ServerIdentity;
use ob_net::pake::RoomId;
use ob_net::quinn;
use ob_net::rendezvous::{
    Found, MAX_CANDIDATES, MAX_MESSAGE, MAX_REGISTRATION, Mode, Refusal, RegisterRequest, Registered, Request, Response,
};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The limits of a meeting server.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RvConfig {
    /// Room parts held in all.
    pub max_registrations: usize,
    /// Room parts one address may hold.
    pub max_per_ip: usize,
    /// How long a registration lasts.
    pub ttl: Duration,
    /// Lookups one address may make at once, and how many more per minute.
    pub lookup_burst: u32,
    pub lookups_per_minute: u32,
    /// The same for registrations.
    pub register_burst: u32,
    pub registers_per_minute: u32,
    /// And for connections of any kind (checked before any work is done for one).
    pub connect_burst: u32,
    pub connects_per_minute: u32,
    /// How long a client has to send its request.
    pub request_timeout: Duration,
    /// How long a lookup entitles its address to open a relay channel to that room.
    pub relay_grant: Duration,
}

impl Default for RvConfig {
    fn default() -> Self {
        Self {
            max_registrations: 4096,
            max_per_ip: 4,
            ttl: MAX_REGISTRATION,
            lookup_burst: 10,
            lookups_per_minute: 30,
            register_burst: 4,
            registers_per_minute: 10,
            connect_burst: 20,
            connects_per_minute: 60,
            request_timeout: Duration::from_secs(5),
            relay_grant: Duration::from_secs(120),
        }
    }
}

/// A token bucket per address.
#[derive(Default)]
struct Buckets(HashMap<IpAddr, (f64, u64)>);

impl Buckets {
    /// Takes one token for `ip` at `now_us`; false when it has none.
    fn take(&mut self, ip: IpAddr, now_us: u64, burst: u32, per_minute: u32) -> bool {
        let (burst, per_us) = (burst as f64, per_minute as f64 / 60.0e6);
        if self.0.len() > 8192 {
            self.0.retain(|_, (t, at)| *t + now_us.saturating_sub(*at) as f64 * per_us < burst);
        }
        let e = self.0.entry(ip).or_insert((burst, now_us));
        e.0 = (e.0 + now_us.saturating_sub(e.1) as f64 * per_us).min(burst);
        e.1 = now_us;
        if e.0 >= 1.0 {
            e.0 -= 1.0;
            true
        } else {
            false
        }
    }
}

struct Entry {
    token: [u8; 16],
    fingerprint: [u8; ob_net::FINGERPRINT_LEN],
    /// (connection, address seen), the order they came in.
    candidates: Vec<(u64, SocketAddr)>,
    expires_us: u64,
}

/// The rules: who holds which room part, what a lookup returns, the limits. No sockets, no clock of its own.
pub struct Registry {
    cfg: RvConfig,
    rooms: HashMap<u32, Entry>,
    lookups: Buckets,
    registers: Buckets,
    connects: Buckets,
    /// (address, room part) to when the right to open a relay channel ends: set by a lookup that found the room.
    grants: HashMap<(IpAddr, u32), u64>,
}

/// What a granted registration needs the caller to do.
#[derive(Debug, PartialEq, Eq)]
pub struct Granted {
    pub reply: Registered,
    /// Connections that hold the room part no more (a takeover): close them.
    pub evicted: Vec<u64>,
}

fn canonical(a: SocketAddr) -> SocketAddr {
    SocketAddr::new(a.ip().to_canonical(), a.port())
}

fn random_token() -> [u8; 16] {
    let mut t = [0u8; 16];
    getrandom::fill(&mut t).expect("system randomness");
    t
}

impl Registry {
    pub fn new(cfg: RvConfig) -> Self {
        Self {
            cfg,
            rooms: HashMap::new(),
            lookups: Buckets::default(),
            registers: Buckets::default(),
            connects: Buckets::default(),
            grants: HashMap::new(),
        }
    }

    /// Room parts held now.
    pub fn len(&self) -> usize {
        self.rooms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rooms.is_empty()
    }

    /// Whether `ip` may open another connection now. Called before anything else is done for it.
    pub fn allow_connect(&mut self, ip: IpAddr, now_us: u64) -> bool {
        self.connects.take(ip.to_canonical(), now_us, self.cfg.connect_burst, self.cfg.connects_per_minute)
    }

    fn held_by(&self, ip: IpAddr) -> usize {
        self.rooms.values().filter(|e| e.candidates.first().is_some_and(|c| c.1.ip() == ip)).count()
    }

    /// Serves a registration that came from `from` on connection `conn`.
    pub fn register(
        &mut self,
        conn: u64,
        from: SocketAddr,
        req: RegisterRequest,
        now_us: u64,
    ) -> Result<Granted, Refusal> {
        let from = canonical(from);
        self.expire(now_us);
        if !self.registers.take(from.ip(), now_us, self.cfg.register_burst, self.cfg.registers_per_minute) {
            return Err(Refusal::RateLimited);
        }
        let ttl_secs = self.cfg.ttl.as_secs().min(u32::MAX as u64) as u32;
        let bits = req.room.bits();
        match req.mode {
            Mode::New => {
                if self.rooms.len() >= self.cfg.max_registrations || self.held_by(from.ip()) >= self.cfg.max_per_ip {
                    return Err(Refusal::Full);
                }
                // The wished room part when it is free, else a free one picked at random.
                let mut room = bits;
                let mut tries = 0;
                while self.rooms.contains_key(&room) {
                    let mut b = [0u8; 4];
                    getrandom::fill(&mut b).expect("system randomness");
                    room = RoomId::from_bits(u32::from_le_bytes(b)).bits();
                    tries += 1;
                    if tries > 64 {
                        return Err(Refusal::Full);
                    }
                }
                let token = random_token();
                self.rooms.insert(
                    room,
                    Entry {
                        token,
                        fingerprint: req.fingerprint,
                        candidates: vec![(conn, from)],
                        expires_us: now_us + self.cfg.ttl.as_micros() as u64,
                    },
                );
                Ok(Granted {
                    reply: Registered { room: RoomId::from_bits(room), token, ttl_secs, observed: from },
                    evicted: vec![],
                })
            }
            Mode::Add | Mode::Takeover => {
                let e = self.rooms.get_mut(&bits).filter(|e| e.token == req.token).ok_or(Refusal::BadToken)?;
                let mut evicted = Vec::new();
                if req.mode == Mode::Takeover {
                    evicted = e.candidates.drain(..).map(|c| c.0).collect();
                    e.token = random_token();
                    e.fingerprint = req.fingerprint;
                    e.expires_us = now_us + self.cfg.ttl.as_micros() as u64;
                } else if e.candidates.len() >= MAX_CANDIDATES && !e.candidates.iter().any(|c| c.1 == from) {
                    return Err(Refusal::Full);
                }
                // The same address again (a re-registration from the same socket) replaces its connection.
                e.candidates.retain(|c| c.1 != from);
                e.candidates.push((conn, from));
                Ok(Granted { reply: Registered { room: req.room, token: e.token, ttl_secs, observed: from }, evicted })
            }
        }
    }

    /// Serves a lookup from `from`: `Ok(None)` when no host holds the room part.
    pub fn lookup(&mut self, from: IpAddr, room: RoomId, now_us: u64) -> Result<Option<Found>, Refusal> {
        if !self.lookups.take(from.to_canonical(), now_us, self.cfg.lookup_burst, self.cfg.lookups_per_minute) {
            return Err(Refusal::RateLimited);
        }
        self.expire(now_us);
        if self.rooms.contains_key(&room.bits()) {
            if self.grants.len() >= 65536 {
                self.grants.retain(|_, end| *end > now_us);
            }
            if self.grants.len() < 65536 {
                self.grants.insert((from.to_canonical(), room.bits()), now_us + self.cfg.relay_grant.as_micros() as u64);
            }
        }
        Ok(self.rooms.get(&room.bits()).map(|e| {
            let mut c: Vec<SocketAddr> = e.candidates.iter().map(|c| c.1).collect();
            c.sort_by_key(|a| a.is_ipv6()); // IPv4 first (stable: registration order within a family)
            Found { fingerprint: e.fingerprint, candidates: c }
        }))
    }

    /// The connections that hold `room`'s addresses (to tell the host about a punch).
    pub fn host_connections(&self, room: RoomId) -> Vec<u64> {
        self.rooms.get(&room.bits()).map(|e| e.candidates.iter().map(|c| c.0).collect()).unwrap_or_default()
    }

    /// Connection `conn` ended: its addresses go, and a room part with none left goes with them (the host left).
    pub fn connection_closed(&mut self, conn: u64) {
        self.rooms.retain(|_, e| {
            e.candidates.retain(|c| c.0 != conn);
            !e.candidates.is_empty()
        });
    }

    /// Drops what has expired.
    pub fn expire(&mut self, now_us: u64) {
        self.rooms.retain(|_, e| e.expires_us > now_us);
        if self.grants.len() > 1024 {
            self.grants.retain(|_, end| *end > now_us);
        }
    }

    /// Whether `ip` looked `room` up (and found it) lately: the right to a relay channel to its host.
    pub fn may_relay(&self, ip: IpAddr, room: u32, now_us: u64) -> bool {
        self.rooms.get(&room).is_some_and(|e| e.expires_us > now_us)
            && self.grants.get(&(ip.to_canonical(), room)).is_some_and(|end| *end > now_us)
    }

    /// Whether `room` is held and `token` is its handover token (the host proves itself to the relay with it).
    pub fn token_ok(&self, room: u32, token: &[u8; 16], now_us: u64) -> bool {
        self.rooms.get(&room).is_some_and(|e| e.expires_us > now_us && &e.token == token)
    }

    /// Whether `room` is held.
    pub fn has_room(&self, room: u32, now_us: u64) -> bool {
        self.rooms.get(&room).is_some_and(|e| e.expires_us > now_us)
    }

    /// Whether `conn` still holds an address (a connection that does not has expired or been taken over).
    pub fn holds(&self, conn: u64) -> bool {
        self.rooms.values().any(|e| e.candidates.iter().any(|c| c.0 == conn))
    }
}

/// What a [`RvGate`] says about one request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RvGateSays {
    Pass,
    /// Refuse this request (as rate limited).
    Refuse,
    /// The player is out: end the connection with these words.
    Out(String),
}

/// An operator's rule outside the meeting server that sees every request (`ob-records`' flood rule): each request
/// after the address is proven (QUIC's retry; for the relay, its cookie), and whether an address is out.
pub trait RvGate: Send + Sync {
    fn request(&self, ip: IpAddr, kind: &'static str) -> RvGateSays;
    /// The words to end `ip`'s connections with while it is out.
    fn out(&self, ip: IpAddr) -> Option<String>;
}

/// The close code of a connection ended by the [`RvGate`] (the client shows its words).
const GATE_CLOSED: u32 = ob_net::rendezvous::CLOSED_BY_OPERATOR;

/// How to start a meeting server.
pub struct Rendezvous {
    pub bind: SocketAddr,
    /// `None`: a fresh identity each start.
    pub identity: Option<ServerIdentity>,
    pub config: RvConfig,
    /// Tests: the seeded lossy link this server sends through.
    pub link: Option<ob_net::LinkProfile>,
    /// Also forward the packets of players that cannot reach their host (on this server's port; `ob-server --relay`).
    /// `None`: no relay (the default).
    pub relay: Option<crate::relay::RelayConfig>,
    /// `None`: no rule but the limits above (the default).
    pub gate: Option<Arc<dyn RvGate>>,
}

impl Rendezvous {
    pub fn new(bind: SocketAddr) -> Self {
        Self { bind, identity: None, config: RvConfig::default(), link: None, relay: None, gate: None }
    }

    pub fn start(self) -> Result<RendezvousHandle, crate::ServerError> {
        let identity = match self.identity {
            Some(i) => i,
            None => ServerIdentity::generate()?,
        };
        let shared = Arc::new(Shared {
            reg: Mutex::new(Registry::new(self.config)),
            hosts: Mutex::default(),
            relay: Mutex::new(crate::relay::RelayState::new(self.relay.unwrap_or_default())),
            origin: std::time::Instant::now(),
            gate: self.gate,
        });
        let relay_on = self.relay.is_some();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (bind, link, sh, cfg) = (self.bind, self.link, shared.clone(), self.config);
        let thread = std::thread::Builder::new().name("ob-rendezvous".into()).spawn(move || {
            rt.block_on(async move {
                let ep = if relay_on {
                    ob_net::listen_relay_server(bind, &identity, link, Arc::new(RelayBridge(sh.clone())))
                } else {
                    ob_net::listen_as(bind, &identity, link, true)
                };
                match ep {
                    Ok(ep) => {
                        let _ = ready_tx.send(ep.local_addr().map_err(ob_net::NetError::from));
                        serve(ep, sh, cfg, stop_rx).await;
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
        })?;
        let addr = ready_rx.recv().map_err(|_| std::io::Error::other("server thread ended"))??;
        Ok(RendezvousHandle { addr, shared, stop: Some(stop_tx), thread: Some(thread) })
    }
}

struct Shared {
    reg: Mutex<Registry>,
    /// The connections of registered hosts, by connection number (a punch notice goes to them).
    hosts: Mutex<HashMap<u64, quinn::Connection>>,
    relay: Mutex<crate::relay::RelayState>,
    origin: std::time::Instant,
    gate: Option<Arc<dyn RvGate>>,
}

/// The relay's packets, from the socket layer into the rules (the registry is locked first, as everywhere).
struct RelayBridge(Arc<Shared>);

impl ob_net::relay::RelayService for RelayBridge {
    fn handle(&self, from: SocketAddr, data: &[u8]) -> Vec<(SocketAddr, Vec<u8>)> {
        if let Some(g) = &self.0.gate {
            // Control messages from a proven address are requests; the forwarded game has its byte budget instead,
            // and stops while its address is out.
            let ip = from.ip().to_canonical();
            let proven = self.0.relay.lock().unwrap_or_else(|e| e.into_inner()).is_proven_control(from, data);
            let pass = if proven { g.request(ip, "relay") == RvGateSays::Pass } else { g.out(ip).is_none() };
            if !pass {
                return Vec::new();
            }
        }
        let now = self.0.now();
        let mut reg = self.0.reg();
        let mut relay = self.0.relay.lock().unwrap_or_else(|e| e.into_inner());
        relay.handle(&mut reg, from, data, now)
    }
}

impl Shared {
    fn now(&self) -> u64 {
        self.origin.elapsed().as_micros() as u64
    }
    fn reg(&self) -> std::sync::MutexGuard<'_, Registry> {
        self.reg.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// A running meeting server.
pub struct RendezvousHandle {
    addr: SocketAddr,
    shared: Arc<Shared>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl RendezvousHandle {
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// What the relay has done so far and holds now: (stats, channels, hosts).
    pub fn relay_state(&self) -> (crate::relay::RelayStats, usize, usize) {
        let now = self.shared.now();
        let reg = self.shared.reg();
        let mut r = self.shared.relay.lock().unwrap_or_else(|e| e.into_inner());
        r.expire(&reg, now);
        (r.stats, r.channels(), r.hosts())
    }

    /// Room parts held now.
    pub fn registrations(&self) -> usize {
        let mut r = self.shared.reg();
        r.expire(self.shared.now());
        r.len()
    }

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

impl Drop for RendezvousHandle {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

async fn serve(ep: quinn::Endpoint, sh: Arc<Shared>, cfg: RvConfig, mut stop: tokio::sync::oneshot::Receiver<()>) {
    let next_id = std::sync::atomic::AtomicU64::new(1);
    let open = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let max_open = cfg.max_registrations + 512;
    let mut sweep = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = &mut stop => break,
            _ = sweep.tick() => {
                // Idle channels and silent hosts end even when no packet arrives to trigger it.
                let now = sh.now();
                let mut reg = sh.reg();
                reg.expire(now);
                sh.relay.lock().unwrap_or_else(|e| e.into_inner()).expire(&reg, now);
            }
            incoming = ep.accept() => {
                let Some(incoming) = incoming else { break };
                // The address a host is registered under is the one its packets come from: prove it first.
                if !incoming.remote_address_validated() {
                    let _ = incoming.retry();
                    continue;
                }
                let ip = incoming.remote_address().ip();
                let ok = open.load(std::sync::atomic::Ordering::Relaxed) < max_open && {
                    let now = sh.now();
                    sh.reg().allow_connect(ip, now)
                };
                if !ok {
                    if let Some(g) = &sh.gate {
                        g.request(ip.to_canonical(), "refused connection");
                    }
                    incoming.refuse();
                    continue;
                }
                // A player who is out is told why, then let go (the connection limit above still holds for them).
                if let Some(why) = sh.gate.as_ref().and_then(|g| g.out(ip.to_canonical())) {
                    let timeout = cfg.request_timeout;
                    tokio::spawn(async move {
                        let Ok(connecting) = incoming.accept() else { return };
                        if let Ok(Ok(conn)) = tokio::time::timeout(timeout, connecting).await {
                            conn.close(GATE_CLOSED.into(), why.as_bytes());
                        }
                    });
                    continue;
                }
                open.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let id = next_id.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let (sh2, open2) = (sh.clone(), open.clone());
                tokio::spawn(async move {
                    connection(incoming, id, sh2.clone(), cfg).await;
                    sh2.reg().connection_closed(id);
                    open2.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                });
            }
        }
    }
    ep.close(0u32.into(), b"server closing");
    let _ = tokio::time::timeout(Duration::from_millis(500), ep.wait_idle()).await;
}

/// Drops a host's connection from [`Shared::hosts`] when its registration loop ends.
struct Forget<'a>(&'a Shared, u64);

impl Drop for Forget<'_> {
    fn drop(&mut self) {
        self.0.hosts.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.1);
    }
}

async fn connection(incoming: quinn::Incoming, id: u64, sh: Arc<Shared>, cfg: RvConfig) {
    let Ok(connecting) = incoming.accept() else { return };
    let Ok(Ok(conn)) = tokio::time::timeout(cfg.request_timeout, connecting).await else { return };
    let from = conn.remote_address();
    let Ok(Ok((mut send, mut recv))) = tokio::time::timeout(cfg.request_timeout, conn.accept_bi()).await else {
        conn.close(1u32.into(), b"no request");
        return;
    };
    let bytes = match tokio::time::timeout(cfg.request_timeout, recv.read_to_end(MAX_MESSAGE)).await {
        Ok(Ok(b)) => b,
        _ => {
            conn.close(1u32.into(), b"no request");
            return;
        }
    };
    let request = Request::decode(&bytes);
    if let Some(g) = &sh.gate {
        let kind = match &request {
            None => "malformed",
            Some(Request::Lookup(_)) => "lookup",
            Some(Request::Meet(_)) => "meet",
            Some(Request::Register(_)) => "register",
        };
        match g.request(from.ip().to_canonical(), kind) {
            RvGateSays::Pass => {}
            RvGateSays::Refuse => {
                let _ = send.write_all(&Response::Refused(Refusal::RateLimited).encode()).await;
                let _ = send.finish();
                let _ = tokio::time::timeout(Duration::from_millis(500), send.stopped()).await;
                conn.close(0u32.into(), b"");
                return;
            }
            RvGateSays::Out(why) => {
                conn.close(GATE_CLOSED.into(), why.as_bytes());
                return;
            }
        }
    }
    let (reply, registered) = match request {
        None => (Response::Refused(Refusal::Malformed), false),
        Some(Request::Lookup(room)) => {
            let now = sh.now();
            match sh.reg().lookup(from.ip(), room, now) {
                Ok(Some(f)) => (Response::Found(f), false),
                Ok(None) => (Response::NotFound, false),
                Err(why) => (Response::Refused(why), false),
            }
        }
        Some(Request::Meet(room)) => {
            // A lookup (same rate limit, same relay grant) that also tells the host to punch towards the address
            // this request came from: QUIC proved that address (a retry), so nobody can aim a host's punches at a
            // third party.
            let now = sh.now();
            let found = sh.reg().lookup(from.ip(), room, now);
            match found {
                Ok(Some(f)) => {
                    let mut id = [0u8; ob_net::punch::ID_LEN];
                    getrandom::fill(&mut id).expect("system randomness");
                    let conns: Vec<quinn::Connection> = {
                        let ids = sh.reg().host_connections(room);
                        let hosts = sh.hosts.lock().unwrap_or_else(|e| e.into_inner());
                        ids.iter().filter_map(|i| hosts.get(i).cloned()).collect()
                    };
                    let notice = ob_net::rendezvous::PunchNotice { peer: canonical(from), id }.encode();
                    for c in conns {
                        let n = notice.clone();
                        tokio::spawn(async move {
                            let io = async {
                                let (mut s, mut r) = c.open_bi().await.ok()?;
                                s.write_all(&n).await.ok()?;
                                s.finish().ok()?;
                                let _ = r.read_to_end(16).await;
                                Some(())
                            };
                            let _ = tokio::time::timeout(Duration::from_secs(5), io).await;
                        });
                    }
                    (Response::Meeting(f, id), false)
                }
                Ok(None) => (Response::NotFound, false),
                Err(why) => (Response::Refused(why), false),
            }
        }
        Some(Request::Register(r)) => {
            let now = sh.now();
            let res = sh.reg().register(id, from, r, now);
            match res {
                Ok(g) => (Response::Registered(g.reply), true),
                Err(why) => (Response::Refused(why), false),
            }
        }
    };
    if send.write_all(&reply.encode()).await.is_err() || send.finish().is_err() {
        return;
    }
    if !registered {
        let _ = tokio::time::timeout(Duration::from_millis(500), send.stopped()).await;
        conn.close(0u32.into(), b"");
        return;
    }
    // A registration holds as long as the host keeps the connection, until it expires or is taken over.
    sh.hosts.lock().unwrap_or_else(|e| e.into_inner()).insert(id, conn.clone());
    let _forget = Forget(&sh, id);
    let mut check = tokio::time::interval(Duration::from_millis(200));
    loop {
        tokio::select! {
            _ = conn.closed() => break,
            _ = check.tick() => {
                if let Some(why) = sh.gate.as_ref().and_then(|g| g.out(from.ip().to_canonical())) {
                    conn.close(GATE_CLOSED.into(), why.as_bytes());
                    break;
                }
                let now = sh.now();
                let mut r = sh.reg();
                r.expire(now);
                if !r.holds(id) {
                    drop(r);
                    conn.close(2u32.into(), b"registration ended");
                    break;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> RvConfig {
        RvConfig { register_burst: 100, registers_per_minute: 6000, max_per_ip: 100, ..RvConfig::default() }
    }

    fn req(mode: Mode, room: u32, token: [u8; 16]) -> RegisterRequest {
        RegisterRequest { mode, room: RoomId::from_bits(room), fingerprint: [5; 16], token }
    }

    fn a(s: &str) -> SocketAddr {
        s.parse().unwrap()
    }

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([198, 51, 100, n])
    }

    #[test]
    fn a_registered_room_part_is_found_with_the_address_the_host_registered_from() {
        let mut r = Registry::new(cfg());
        let g = r.register(1, a("203.0.113.7:27020"), req(Mode::New, 0x12345, [0; 16]), 0).unwrap();
        assert_eq!(g.reply.room.bits(), 0x12345, "the wished room part, when free");
        assert_eq!(g.reply.observed, a("203.0.113.7:27020"));
        let f = r.lookup(ip(1), RoomId::from_bits(0x12345), 10).unwrap().unwrap();
        assert_eq!(f.candidates, vec![a("203.0.113.7:27020")]);
        assert_eq!(f.fingerprint, [5; 16]);
        assert_eq!(r.lookup(ip(1), RoomId::from_bits(0x54321), 10).unwrap(), None);
    }

    #[test]
    fn a_taken_room_part_gets_another_and_tokens_differ() {
        let mut r = Registry::new(cfg());
        let g1 = r.register(1, a("203.0.113.7:1"), req(Mode::New, 77, [0; 16]), 0).unwrap();
        let g2 = r.register(2, a("203.0.113.8:1"), req(Mode::New, 77, [0; 16]), 0).unwrap();
        assert_ne!(g1.reply.room, g2.reply.room);
        assert_ne!(g1.reply.token, g2.reply.token);
        assert_eq!(r.len(), 2);
    }

    #[test]
    fn a_room_part_ends_when_the_host_leaves_and_after_the_time_limit() {
        let mut r = Registry::new(RvConfig { ttl: Duration::from_secs(24 * 3600), ..cfg() });
        r.register(1, a("203.0.113.7:1"), req(Mode::New, 1, [0; 16]), 0).unwrap();
        r.register(2, a("203.0.113.8:1"), req(Mode::New, 2, [0; 16]), 0).unwrap();
        r.connection_closed(1);
        assert_eq!(r.lookup(ip(1), RoomId::from_bits(1), 5).unwrap(), None, "the host left");
        assert!(r.lookup(ip(1), RoomId::from_bits(2), 5).unwrap().is_some());
        let day = 24 * 3600 * 1_000_000u64;
        assert!(r.lookup(ip(1), RoomId::from_bits(2), day - 1).unwrap().is_some(), "just before 24 h");
        assert_eq!(r.lookup(ip(1), RoomId::from_bits(2), day).unwrap(), None, "at 24 h");
        assert!(r.is_empty());
        assert!(!r.holds(2));
    }

    #[test]
    fn the_token_adds_an_address_or_hands_the_room_part_over_and_nothing_else_does() {
        let mut r = Registry::new(cfg());
        let g = r.register(1, a("203.0.113.7:27020"), req(Mode::New, 9, [0; 16]), 0).unwrap().reply;
        // Without the token, nobody adds or takes over.
        assert_eq!(r.register(2, a("203.0.113.9:1"), req(Mode::Add, 9, [1; 16]), 1).unwrap_err(), Refusal::BadToken);
        assert_eq!(
            r.register(2, a("203.0.113.9:1"), req(Mode::Takeover, 9, [1; 16]), 1).unwrap_err(),
            Refusal::BadToken
        );
        assert_eq!(
            r.register(2, a("203.0.113.9:1"), req(Mode::Add, 10, g.token), 1).unwrap_err(),
            Refusal::BadToken,
            "no such room part"
        );
        // The same host adds its IPv6 address: IPv4 stays first in the answer.
        r.register(3, a("[2001:db8::7]:27020"), req(Mode::Add, 9, g.token), 2).unwrap();
        let f = r.lookup(ip(1), RoomId::from_bits(9), 3).unwrap().unwrap();
        assert_eq!(f.candidates, vec![a("203.0.113.7:27020"), a("[2001:db8::7]:27020")]);
        // A successor takes over: the old addresses go, the old holder's connections are named, the token is new.
        let t = r.register(4, a("203.0.113.50:4000"), req(Mode::Takeover, 9, g.token), 4).unwrap();
        assert_eq!(t.evicted, vec![1, 3]);
        assert_ne!(t.reply.token, g.token);
        let f = r.lookup(ip(1), RoomId::from_bits(9), 5).unwrap().unwrap();
        assert_eq!(f.candidates, vec![a("203.0.113.50:4000")]);
        // The old token is dead; the old host leaving does not end the room part.
        assert_eq!(
            r.register(5, a("203.0.113.7:27020"), req(Mode::Add, 9, g.token), 6).unwrap_err(),
            Refusal::BadToken
        );
        r.connection_closed(1);
        r.connection_closed(3);
        assert!(r.lookup(ip(1), RoomId::from_bits(9), 7).unwrap().is_some());
    }

    #[test]
    fn an_address_list_holds_at_most_four_candidates() {
        let mut r = Registry::new(cfg());
        let g = r.register(1, a("203.0.113.7:1"), req(Mode::New, 9, [0; 16]), 0).unwrap().reply;
        for i in 2..=4u16 {
            r.register(i as u64, a(&format!("203.0.113.{}:1", 7 + i)), req(Mode::Add, 9, g.token), 1).unwrap();
        }
        assert_eq!(r.register(9, a("203.0.113.99:1"), req(Mode::Add, 9, g.token), 1).unwrap_err(), Refusal::Full);
    }

    #[test]
    fn lookups_are_rate_limited_per_address_and_refill() {
        let mut r = Registry::new(RvConfig { lookup_burst: 3, lookups_per_minute: 60, ..cfg() });
        for _ in 0..3 {
            assert!(r.lookup(ip(1), RoomId::from_bits(1), 0).is_ok());
        }
        assert_eq!(r.lookup(ip(1), RoomId::from_bits(1), 0).unwrap_err(), Refusal::RateLimited);
        // Another address is not affected, and the first one refills at 60 per minute (one a second).
        assert!(r.lookup(ip(2), RoomId::from_bits(1), 0).is_ok());
        assert_eq!(r.lookup(ip(1), RoomId::from_bits(1), 500_000).unwrap_err(), Refusal::RateLimited);
        assert!(r.lookup(ip(1), RoomId::from_bits(1), 1_000_000).is_ok());
        assert_eq!(r.lookup(ip(1), RoomId::from_bits(1), 1_000_001).unwrap_err(), Refusal::RateLimited);
        // An IPv4 address and the same one mapped into IPv6 are one address.
        let mapped: IpAddr = "::ffff:198.51.100.1".parse().unwrap();
        assert_eq!(r.lookup(mapped, RoomId::from_bits(1), 1_000_002).unwrap_err(), Refusal::RateLimited);
    }

    #[test]
    fn registrations_and_connections_are_rate_limited_and_capped() {
        let mut r = Registry::new(RvConfig {
            register_burst: 2,
            registers_per_minute: 6,
            max_per_ip: 2,
            ..RvConfig::default()
        });
        r.register(1, a("203.0.113.7:1"), req(Mode::New, 1, [0; 16]), 0).unwrap();
        r.register(2, a("203.0.113.7:2"), req(Mode::New, 2, [0; 16]), 0).unwrap();
        assert_eq!(r.register(3, a("203.0.113.7:3"), req(Mode::New, 3, [0; 16]), 0).unwrap_err(), Refusal::RateLimited);
        // Later, the per-address cap holds (two room parts) even when the rate allows.
        assert_eq!(
            r.register(3, a("203.0.113.7:3"), req(Mode::New, 3, [0; 16]), 60_000_000).unwrap_err(),
            Refusal::Full
        );
        let mut r = Registry::new(RvConfig { max_registrations: 1, ..cfg() });
        r.register(1, a("203.0.113.7:1"), req(Mode::New, 1, [0; 16]), 0).unwrap();
        assert_eq!(r.register(2, a("203.0.113.8:1"), req(Mode::New, 2, [0; 16]), 0).unwrap_err(), Refusal::Full);
        let mut r = Registry::new(RvConfig { connect_burst: 2, connects_per_minute: 60, ..cfg() });
        assert!(r.allow_connect(ip(1), 0) && r.allow_connect(ip(1), 0));
        assert!(!r.allow_connect(ip(1), 0));
        assert!(r.allow_connect(ip(2), 0));
    }
}
