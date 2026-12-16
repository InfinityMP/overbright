//! The Hub on QUIC.

use crate::hub::{ConnId, Hub, Out, ServerConfig};
use ob_net::quinn;
use ob_net::{AttemptGuard, CodeStatus, JoinCode, Limits, LinkProfile, RoomCode, ServerIdentity};
use ob_net_proto::codec::{decode_control, decode_datagram, encode_control, encode_datagram};
use ob_net_proto::*;
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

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
}

impl Server {
    pub fn new(bind: SocketAddr) -> Self {
        Self {
            bind,
            identity: None,
            config: ServerConfig::default(),
            link: None,
            max_per_ip: 8,
            code: None,
            limits: Limits::default(),
            accept_long_codes: true,
            discovery: Some(ob_net::discovery::DISCOVERY_PORT),
        }
    }

    /// Starts the server on a thread of its own and returns at once.
    pub fn start(self) -> Result<ServerHandle, ServerError> {
        let identity = match self.identity {
            Some(i) => i,
            None => ServerIdentity::generate()?,
        };
        let fingerprint = identity.fingerprint();
        let code = self.code.unwrap_or_else(RoomCode::generate);
        let auth = Arc::new(Auth {
            guard: AttemptGuard::with_limits(code, self.limits),
            cert_hash: identity.cert_hash(),
            accept_long_codes: self.accept_long_codes,
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let stats = Arc::new(LiveStats::default());
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (bind, cfg, link, per_ip, st) = (self.bind, self.config, self.link, self.max_per_ip, stats.clone());
        let (auth2, discovery) = (auth.clone(), self.discovery);
        let (disc_tx, disc_rx) = std::sync::mpsc::channel();
        let thread = std::thread::Builder::new().name("ob-server".into()).spawn(move || {
            rt.block_on(async move {
                match ob_net::listen(bind, &identity, link) {
                    Ok(ep) => {
                        let addr = ep.local_addr();
                        let port = addr.as_ref().ok().map(|a| a.port());
                        let _ = ready_tx.send(addr.map_err(ob_net::NetError::from));
                        let disc = match (discovery, port) {
                            (Some(p), Some(a)) => answer_discovery(p, a, auth2.clone()),
                            _ => None,
                        };
                        let _ = disc_tx.send(disc.as_ref().map(|d| d.0));
                        serve(ep, cfg, per_ip, st, auth2, stop_rx).await;
                        if let Some((_, t)) = disc {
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
        Ok(ServerHandle { addr, fingerprint, auth, discovery_port, stop: Some(stop_tx), thread: Some(thread), stats })
    }
}

/// What proves a joiner to this host.
struct Auth {
    /// The room code and its tries.
    guard: AttemptGuard,
    /// The SHA-256 of this server's certificate, which the joiner's proof covers.
    cert_hash: [u8; 32],
    accept_long_codes: bool,
}

/// Answers "who hosts room R here" questions for the current room part on a UDP port of its own. Returns the port and
/// the task (to stop it), or None when the port is taken.
fn answer_discovery(port: u16, listen_port: u16, auth: Arc<Auth>) -> Option<(u16, tokio::task::JoinHandle<()>)> {
    let std_sock = std::net::UdpSocket::bind(("0.0.0.0", port)).ok()?;
    std_sock.set_nonblocking(true).ok()?;
    let bound = std_sock.local_addr().ok()?.port();
    let sock = tokio::net::UdpSocket::from_std(std_sock).ok()?;
    let task = tokio::spawn(async move {
        let mut buf = [0u8; 64];
        while let Ok((n, from)) = sock.recv_from(&mut buf).await {
            if let Some(a) = ob_net::discovery::answer_for(&buf[..n], auth.guard.code().room, listen_port) {
                let _ = sock.send_to(&a, from).await;
            }
        }
    });
    Some((bound, task))
}

/// Numbers for logs and the Host game's UI.
#[derive(Default)]
struct LiveStats {
    players: AtomicUsize,
    rooms: AtomicUsize,
    conns: AtomicUsize,
    kicks: AtomicUsize,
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
}

impl ServerHandle {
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
    Connect(ConnId, mpsc::Sender<ConnOut>, bool),
    Control(ConnId, ClientMsg),
    Datagram(ConnId, DatagramUp),
    Malformed(ConnId, bool),
    Disconnect(ConnId),
}

enum ConnOut {
    Frame(Vec<u8>),
    Datagram(Vec<u8>),
    Close,
}

async fn serve(
    ep: quinn::Endpoint,
    cfg: ServerConfig,
    per_ip: usize,
    stats: Arc<LiveStats>,
    auth: Arc<Auth>,
    mut stop: tokio::sync::oneshot::Receiver<()>,
) {
    let origin = Instant::now();
    let max_conns = cfg.max_players * 2;
    let hello_timeout = Duration::from_micros(cfg.hello_timeout_us);
    let (ev_tx, mut ev_rx) = mpsc::channel::<Ev>(4096);
    let mut hub = Hub::new(cfg);
    let mut outs: HashMap<ConnId, mpsc::Sender<ConnOut>> = HashMap::new();
    let next_id = AtomicU64::new(1);
    let open = Arc::new(AtomicUsize::new(0));
    let per_ip_open: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let now = |o: &Instant| o.elapsed().as_micros() as u64;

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
                tokio::spawn(async move {
                    connection(incoming, cid, tx, hello_timeout, auth2).await;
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
                    Ev::Connect(cid, tx, resume_only) => {
                        outs.insert(cid, tx);
                        if resume_only { hub.connect_resume_only(cid, t) } else { hub.connect(cid, t) }
                    }
                    Ev::Control(cid, m) => hub.control(cid, m, t),
                    Ev::Datagram(cid, d) => hub.datagram(cid, d, t),
                    Ev::Malformed(cid, fatal) => hub.malformed(cid, fatal, t),
                    Ev::Disconnect(cid) => { outs.remove(&cid); hub.disconnect(cid, t); }
                }
                dispatch(&mut hub, &mut outs, &stats);
            }
            _ = tick.tick() => {
                hub.tick(now(&origin));
                dispatch(&mut hub, &mut outs, &stats);
            }
        }
    }
    hub.shutdown(now(&origin));
    dispatch(&mut hub, &mut outs, &stats);
    tokio::time::sleep(Duration::from_millis(100)).await;
    ep.close(0u32.into(), b"server closing");
    let _ = tokio::time::timeout(Duration::from_millis(500), ep.wait_idle()).await;
}

fn dispatch(hub: &mut Hub, outs: &mut HashMap<ConnId, mpsc::Sender<ConnOut>>, stats: &LiveStats) {
    for o in hub.drain() {
        match o {
            Out::Control(cid, m) => {
                if matches!(m, ServerMsg::Kicked(_)) {
                    stats.kicks.fetch_add(1, Ordering::Relaxed);
                }
                if let (Some(tx), Ok(f)) = (outs.get(&cid), encode_control(&m)) {
                    // A client that does not drain its control stream is dropped rather than buffered for.
                    if tx.try_send(ConnOut::Frame(f)).is_err() {
                        outs.remove(&cid);
                    }
                }
            }
            Out::Datagram(cid, d) => {
                if let (Some(tx), Ok(b)) = (outs.get(&cid), encode_datagram(&d)) {
                    let _ = tx.try_send(ConnOut::Datagram(b)); // datagrams may be lost
                }
            }
            Out::Close(cid) => {
                if let Some(tx) = outs.remove(&cid) {
                    let _ = tx.try_send(ConnOut::Close);
                }
            }
        }
    }
    stats.players.store(hub.player_count(), Ordering::Relaxed);
    stats.rooms.store(hub.room_count(), Ordering::Relaxed);
    stats.conns.store(hub.conn_count(), Ordering::Relaxed);
}

/// One connection: handshake, the control stream, then reading until it ends.
async fn connection(incoming: quinn::Incoming, cid: ConnId, ev: mpsc::Sender<Ev>, hello_timeout: Duration, auth: Arc<Auth>) {
    let Ok(connecting) = incoming.accept() else { return };
    let Ok(Ok(conn)) = tokio::time::timeout(hello_timeout, connecting).await else { return };
    // Which kind of code the joiner has: a short code's joiner proves the secret first; a long code's has pinned the
    // certificate already.
    let alpn = conn
        .handshake_data()
        .and_then(|d| d.downcast::<quinn::crypto::rustls::HandshakeData>().ok())
        .and_then(|d| d.protocol.clone());
    // Nothing of the room reaches the connection, and nothing it sends is read, before this decision: the control
    // stream is accepted and the hub told only after it.
    let resume_only = if alpn.as_deref() == Some(ob_net::PAKE_ALPN) {
        if let Err(why) = ob_net::pake::authenticate_host(&conn, &auth.guard, &auth.cert_hash, hello_timeout).await {
            log::info!("a joiner was not accepted: {why:?}");
            conn.close(3u32.into(), b"not accepted");
            return;
        }
        false
    } else {
        !auth.accept_long_codes
    };
    let Ok(Ok((send, mut recv))) = tokio::time::timeout(hello_timeout, conn.accept_bi()).await else {
        conn.close(1u32.into(), b"no control stream");
        return;
    };
    let (out_tx, out_rx) = mpsc::channel::<ConnOut>(256);
    if ev.send(Ev::Connect(cid, out_tx, resume_only)).await.is_err() {
        return;
    }
    let writer = tokio::spawn(write_loop(conn.clone(), send, out_rx));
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
                                    Ok(m) => Ev::Control(cid, m),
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
                        Ok(m) => Ev::Datagram(cid, m),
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
    let _ = tokio::time::timeout(Duration::from_millis(700), writer).await;
    conn.close(0u32.into(), b"");
}

async fn write_loop(conn: quinn::Connection, mut send: quinn::SendStream, mut rx: mpsc::Receiver<ConnOut>) {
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
                let _ = tokio::time::timeout(Duration::from_millis(500), send.stopped()).await;
                conn.close(2u32.into(), b"closed by the server");
                break;
            }
        }
    }
}
