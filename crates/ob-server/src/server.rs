//! The Hub on QUIC.

use crate::hub::{ConnId, Hub, Out, ServerConfig};
use ob_net::quinn;
use ob_net::{JoinCode, LinkProfile, ServerIdentity};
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
}

impl Server {
    pub fn new(bind: SocketAddr) -> Self {
        Self { bind, identity: None, config: ServerConfig::default(), link: None, max_per_ip: 8 }
    }

    /// Starts the server on a thread of its own and returns at once.
    pub fn start(self) -> Result<ServerHandle, ServerError> {
        let identity = match self.identity {
            Some(i) => i,
            None => ServerIdentity::generate()?,
        };
        let fingerprint = identity.fingerprint();
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let stats = Arc::new(LiveStats::default());
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (bind, cfg, link, per_ip, st) = (self.bind, self.config, self.link, self.max_per_ip, stats.clone());
        let thread = std::thread::Builder::new().name("ob-server".into()).spawn(move || {
            rt.block_on(async move {
                match ob_net::listen(bind, &identity, link) {
                    Ok(ep) => {
                        let addr = ep.local_addr();
                        let _ = ready_tx.send(addr.map_err(ob_net::NetError::from));
                        serve(ep, cfg, per_ip, st, stop_rx).await;
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
        })?;
        let addr = ready_rx.recv().map_err(|_| std::io::Error::other("server thread ended"))??;
        Ok(ServerHandle { addr, fingerprint, stop: Some(stop_tx), thread: Some(thread), stats })
    }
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

    /// The code a player joins with, for the server as reachable at `ip` (the listening port is kept).
    pub fn join_code(&self, ip: IpAddr) -> JoinCode {
        JoinCode::new(SocketAddr::new(ip, self.addr.port()), self.fingerprint)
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
    Connect(ConnId, mpsc::Sender<ConnOut>),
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
                let (cid, tx, open2, ips) = (next_id.fetch_add(1, Ordering::Relaxed), ev_tx.clone(), open.clone(), per_ip_open.clone());
                tokio::spawn(async move {
                    connection(incoming, cid, tx, hello_timeout).await;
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
                    Ev::Connect(cid, tx) => { outs.insert(cid, tx); hub.connect(cid, t); }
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
async fn connection(incoming: quinn::Incoming, cid: ConnId, ev: mpsc::Sender<Ev>, hello_timeout: Duration) {
    let Ok(connecting) = incoming.accept() else { return };
    let Ok(Ok(conn)) = tokio::time::timeout(hello_timeout, connecting).await else { return };
    let Ok(Ok((send, mut recv))) = tokio::time::timeout(hello_timeout, conn.accept_bi()).await else {
        conn.close(1u32.into(), b"no control stream");
        return;
    };
    let (out_tx, out_rx) = mpsc::channel::<ConnOut>(256);
    if ev.send(Ev::Connect(cid, out_tx)).await.is_err() {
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
