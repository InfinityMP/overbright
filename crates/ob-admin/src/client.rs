//! One admin session: the hello, requests and their answers, pages, live updates.
//!
//! - **Blocking and plain**: [`Client`] owns one stream and is driven by one thread (the CLI's, or [`crate::live`]'s
//!   background thread for Studio). Requests are answered in order; live updates that come in between are kept in a
//!   queue ([`Client::next_event`]).
//! - **Paced**: the server answers at most [`limits::REQUEST_BURST`] requests at once, then
//!   [`limits::REQUESTS_PER_SEC`] a second, and refuses the rest. The client keeps to the same budget itself (it waits
//!   instead), so reading every page of a long list never meets the server's refusal; one that comes anyway is
//!   waited out and sent again once.
//! - **Checked**: every message has passed the protocol's validators ([`decode_down`]); a `Welcome` must carry a role
//!   on the socket; another version is [`Error::Version`] with the words of [`version_words`].

use crate::Error;
use crate::ssh::Tunnel;
use ob_net_proto::admin::*;
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How a client reaches the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// The server's local socket on this machine (`--socket PATH`).
    Socket(PathBuf),
    /// Through `ssh -L` to the server's socket on another machine (`--ssh USER@HOST`).
    Ssh(crate::ssh::SshWay),
    /// With an operator key over the server's own port (`--remote HOST:PORT --pin CODE --key FILE`; the server's
    /// `admin-remote` must be on and the key in its keys file).
    Remote(RemoteWay),
}

/// The key way: where the server is, the certificate it must show, and the operator key that signs in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteWay {
    /// `HOST:PORT` (a name, an IPv4 address, or `[IPv6]:PORT`); the port is the game's (default 27020).
    pub addr: String,
    /// The server certificate's fingerprint: its long code's 16 bytes or the whole 32-byte SHA-256.
    pub pin: Vec<u8>,
    /// The operator key file (`ob-server admin key new`).
    pub key: PathBuf,
}

/// How long the key way's connection may take.
pub const REMOTE_CONNECT_WAIT: Duration = Duration::from_secs(10);

impl RemoteWay {
    /// The server's address: `addr` resolved, the game's default port when none is given.
    pub fn resolve(&self) -> Result<std::net::SocketAddr, Error> {
        use std::net::ToSocketAddrs;
        let a = self.addr.trim();
        // An IP address with or without a port (IPv6 bare or in brackets): the one shared parser; names go on below.
        let with_port = if let Ok(sa) = ob_net::parse_server_addr(a) {
            sa.to_string()
        } else if a.rsplit_once(':').is_some_and(|(_, p)| p.parse::<u16>().is_ok()) {
            a.to_string()
        } else {
            format!("{a}:{}", ob_net::DEFAULT_PORT)
        };
        with_port
            .to_socket_addrs()
            .map_err(|e| Error::Connect(format!("{}: {e}", self.addr)))?
            .next()
            .ok_or_else(|| Error::Connect(format!("{}: no address", self.addr)))
    }
}

/// A pin as the operator types it: 32 or 64 hex digits, groups of four joined by `-` allowed (`3f2a-9c01-…`, the way
/// the server shows its fingerprint).
pub fn parse_pin(s: &str) -> Result<Vec<u8>, String> {
    let h: String = s.trim().chars().filter(|c| *c != '-' && *c != ':' && !c.is_whitespace()).collect();
    if (h.len() != 32 && h.len() != 64) || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("a pin is the server's fingerprint: 32 hex digits (its long code's), or the certificate's 64".into());
    }
    Ok((0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap()).collect())
}

/// What signs a key way's challenge: the operator key, and this connection's binding (its TLS exporter and the
/// server certificate's hash).
pub struct Signer<'a> {
    pub key: &'a crate::keys::OperatorKey,
    pub export: [u8; 32],
    pub cert_hash: [u8; 32],
}

impl Way {
    /// How it is reached, in words for a header ("this machine", "through ssh op@lakeside").
    pub fn words(&self) -> String {
        match self {
            Way::Socket(_) => "this machine".into(),
            Way::Ssh(s) => format!("through ssh {}", s.dest),
            Way::Remote(r) => format!("with an operator key at {}", r.addr),
        }
    }
}

/// The server's welcome on an open session.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Welcome {
    pub version: u16,
    pub server_build: String,
    pub room_protocol: u16,
    pub features: u32,
    pub role: Role,
    pub undo_secs: u32,
    pub server_name: String,
}

/// A byte stream the frames go over: the local socket, the ssh tunnel's local end (also a socket), later a QUIC
/// stream (L6's key way).
pub trait Stream: Read + Write + Send {
    /// A read that waits at most this long (None: forever).
    fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()>;
}

impl Stream for ob_net::admin_remote::AdminLink {
    fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        ob_net::admin_remote::AdminLink::set_read_timeout(self, t)
    }
}

#[cfg(unix)]
impl Stream for std::os::unix::net::UnixStream {
    fn set_read_timeout(&self, t: Option<Duration>) -> io::Result<()> {
        std::os::unix::net::UnixStream::set_read_timeout(self, t)
    }
}

/// How long the hello may take before the server counts as not answering. Generous: the server writes each session's
/// audit line to disk (`fdatasync`) in its own step before it answers, which a busy disk can hold up for seconds.
pub const HELLO_WAIT: Duration = Duration::from_secs(120);
/// How long one answer may take. An action waits for its audit line on disk, and for the lines and state files before it:
/// each can take a busy disk tens of seconds. Giving up earlier would leave an action that the server still carries out
/// without its answer. A session that ends is noticed at once, whatever this says.
pub const ANSWER_WAIT: Duration = Duration::from_secs(120);
/// The most pages one list read takes (a server's lists are capped well below this; a broken one cannot loop us).
const MAX_PAGES: usize = 1000;

/// A token bucket on the client's side, the server's request budget.
#[derive(Debug)]
struct Pace {
    have: f64,
    at: Instant,
}

impl Pace {
    fn new() -> Self {
        Pace { have: f64::from(limits::REQUEST_BURST) - 2.0, at: Instant::now() }
    }

    /// Waits until a request may go, and takes it. A little under the server's rate, so clocks never disagree.
    fn take(&mut self) {
        let rate = f64::from(limits::REQUESTS_PER_SEC) * 0.9;
        loop {
            let now = Instant::now();
            self.have = (self.have + now.duration_since(self.at).as_secs_f64() * rate)
                .min(f64::from(limits::REQUEST_BURST) - 2.0);
            self.at = now;
            if self.have >= 1.0 {
                self.have -= 1.0;
                return;
            }
            std::thread::sleep(Duration::from_secs_f64((1.0 - self.have) / rate));
        }
    }
}

/// An open admin session.
pub struct Client {
    stream: Box<dyn Stream>,
    frames: ob_net_proto::codec::FrameReader,
    welcome: Welcome,
    next_id: u32,
    events: VecDeque<AdminEvent>,
    pace: Pace,
    reads: u32,
    /// Kept for as long as the session lives: the ssh child and its local socket.
    _tunnel: Option<Tunnel>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").field("welcome", &self.welcome).finish_non_exhaustive()
    }
}

/// The id an answer echoes: `Some(Some(id))` for a request's answer, `Some(None)` for a session refusal, None for a
/// live update or a message no request asks for.
fn answer_id(m: &AdminDown) -> Option<Option<u32>> {
    use AdminDown::*;
    Some(Some(match m {
        Refused { id, .. } => return Some(*id),
        Status { id, .. } | Sessions { id, .. } | Players { id, .. } | Player { id, .. } | Bans { id, .. } => *id,
        Mutes { id, .. } | Audit { id, .. } | Reports { id, .. } | Cases { id, .. } | Subscribed { id, .. } => *id,
        Done { id, .. } | Keys { id, .. } | AuditChecked { id, .. } | Case { id, .. } => *id,
        Welcome { .. } | Event(_) | SignedIn { .. } => return None,
    }))
}

/// The request's id, if it has one.
pub fn request_id(m: &AdminUp) -> Option<u32> {
    use AdminUp::*;
    Some(match m {
        Status { id } | Sessions { id, .. } | Players { id, .. } | Player { id, .. } | Bans { id, .. } => *id,
        Mutes { id, .. } | Audit { id, .. } | Reports { id, .. } | Cases { id, .. } | Subscribe { id, .. } => *id,
        Kick { id, .. } | Mute { id, .. } | Unmute { id, .. } | Ban { id, .. } | Unban { id, .. } => *id,
        Undo { id, .. } | CaseNote { id, .. } | Keys { id } | AuditVerify { id } | Case { id, .. } => *id,
        Hello { .. } | Prove { .. } | Bye => return None,
    })
}

fn set_id(m: &mut AdminUp, new: u32) {
    use AdminUp::*;
    match m {
        Status { id } | Sessions { id, .. } | Players { id, .. } | Player { id, .. } | Bans { id, .. } => *id = new,
        Mutes { id, .. } | Audit { id, .. } | Reports { id, .. } | Cases { id, .. } | Subscribe { id, .. } => *id = new,
        Kick { id, .. } | Mute { id, .. } | Unmute { id, .. } | Ban { id, .. } | Unban { id, .. } => *id = new,
        Undo { id, .. } | CaseNote { id, .. } | Keys { id } | AuditVerify { id } | Case { id, .. } => *id = new,
        Hello { .. } | Prove { .. } | Bye => {}
    }
}

impl Client {
    /// Connects the way given and says hello as `client` ("ob-server-admin 0.16.0", "studio 0.16.0"; cut to
    /// [`limits::CLIENT_CHARS`]).
    pub fn connect(way: &Way, client: &str) -> Result<Client, Error> {
        match way {
            Way::Socket(p) => {
                let s = open_socket(p)?;
                Client::hello(s, client, None)
            }
            Way::Ssh(w) => {
                let t = Tunnel::open(w)?;
                let s = open_socket(t.local())?;
                // The forward is in use now; nobody else needs its path (the ssh child keeps its connection).
                t.forget_path();
                Client::hello(s, client, Some(t))
            }
            Way::Remote(r) => {
                // The key first: a missing or wrong file is said before anything goes on the network.
                let key = crate::keys::OperatorKey::load(&r.key).map_err(Error::Connect)?;
                let addr = r.resolve()?;
                let link = ob_net::admin_remote::AdminLink::connect(addr, &r.pin, REMOTE_CONNECT_WAIT)
                    .map_err(|e| match e {
                        ob_net::NetError::WrongPin(w) => Error::WrongPin(w),
                        e => Error::Connect(format!("{}: {e}", r.addr)),
                    })?;
                let signer = Signer { key: &key, export: link.export(), cert_hash: link.server_cert_hash() };
                Client::hello_signed(Box::new(link), client, None, Some(signer))
            }
        }
    }

    /// Says hello on an open stream (the transports above; tests).
    pub fn hello(stream: Box<dyn Stream>, client: &str, tunnel: Option<Tunnel>) -> Result<Client, Error> {
        Client::hello_signed(stream, client, tunnel, None)
    }

    /// [`Client::hello`] that answers a key way's challenge with `signer` (the server's `Welcome` carries a challenge
    /// and no role; `Prove` → `SignedIn`). With a signer, a welcome without a challenge is refused: the key way's
    /// server must ask for the proof.
    pub fn hello_signed(
        stream: Box<dyn Stream>,
        client: &str,
        tunnel: Option<Tunnel>,
        signer: Option<Signer<'_>>,
    ) -> Result<Client, Error> {
        let mut words = admin_text_clean(client, limits::CLIENT_CHARS);
        if words.is_empty() {
            words = "ob-admin".into();
        }
        let mut c = Client {
            stream,
            frames: frame_reader(limits::MAX_FRAME),
            welcome: Welcome {
                version: 0,
                server_build: String::new(),
                room_protocol: 0,
                features: 0,
                role: Role::Watch,
                undo_secs: 0,
                server_name: String::new(),
            },
            next_id: 1,
            events: VecDeque::new(),
            pace: Pace::new(),
            reads: 0,
            _tunnel: tunnel,
        };
        c.send(&AdminUp::Hello { version: ADMIN_VERSION, client: words })?;
        let until = Instant::now() + HELLO_WAIT;
        match c.recv_until(until)? {
            Some(AdminDown::Welcome {
                version,
                server_build,
                room_protocol,
                features,
                role,
                challenge,
                undo_secs,
                server_name,
            }) => {
                let role = match (role, challenge, signer) {
                    (Some(r), None, None) => r,
                    (Some(_), None, Some(_)) => {
                        return Err(Error::Protocol("the server gave a role without asking for the key's proof".into()));
                    }
                    (None, Some(_), None) => {
                        return Err(Error::Protocol(
                            "the server asks for an operator key's proof; connect with --remote and --key".into(),
                        ));
                    }
                    (None, Some(nonce), Some(s)) => {
                        let public = s.key.public();
                        let sig = s.key.sign(&sign_in_message(&s.export, &s.cert_hash, &nonce, &public));
                        let mut a = [0u8; 32];
                        let mut b = [0u8; 32];
                        a.copy_from_slice(&sig[..32]);
                        b.copy_from_slice(&sig[32..]);
                        c.send(&AdminUp::Prove { key: public, sig: Signature(a, b) })?;
                        match c.recv_until(Instant::now() + HELLO_WAIT)? {
                            Some(AdminDown::SignedIn { role }) => role,
                            Some(AdminDown::Refused { why, .. }) => return Err(Error::Refused(why)),
                            Some(other) => {
                                return Err(Error::Protocol(format!("the server's answer to the proof: {other:?}")));
                            }
                            None => return Err(Error::Closed),
                        }
                    }
                    _ => {
                        return Err(Error::Protocol("a welcome with both or neither of a role and a challenge".into()));
                    }
                };
                c.welcome = Welcome { version, server_build, room_protocol, features, role, undo_secs, server_name };
                Ok(c)
            }
            Some(AdminDown::Refused { id: None, why: AdminRefusal::Version { server } }) => {
                Err(Error::Version { server })
            }
            Some(AdminDown::Refused { why, .. }) => Err(Error::Refused(why)),
            Some(other) => Err(Error::Protocol(format!("the server's first message is not a welcome: {other:?}"))),
            None => Err(Error::Closed),
        }
    }

    pub fn welcome(&self) -> &Welcome {
        &self.welcome
    }

    pub fn role(&self) -> Role {
        self.welcome.role
    }

    /// Requests sent on this session (what the server's `session-close` line counts as reads, plus actions).
    pub fn requests_sent(&self) -> u32 {
        self.reads
    }

    fn send(&mut self, m: &AdminUp) -> Result<(), Error> {
        let bytes = encode(m).map_err(|e| Error::Protocol(format!("a request does not encode: {e:?}")))?;
        self.stream.write_all(&bytes).map_err(Error::io)?;
        self.stream.flush().map_err(Error::io)
    }

    /// The next message before `until`; Ok(None): the server closed the stream. A timeout is [`Error::Timeout`].
    fn recv_until(&mut self, until: Instant) -> Result<Option<AdminDown>, Error> {
        let mut buf = [0u8; 16 * 1024];
        loop {
            match self.frames.next_frame() {
                Ok(Some(p)) => {
                    return decode_down(&p)
                        .map(Some)
                        .map_err(|e| Error::Protocol(format!("a message from the server does not read: {e:?}")));
                }
                Ok(None) => {}
                Err(e) => return Err(Error::Protocol(format!("a frame from the server is wrong: {e:?}"))),
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Error::Timeout);
            }
            self.stream.set_read_timeout(Some(left.max(Duration::from_millis(1)))).map_err(Error::io)?;
            match self.stream.read(&mut buf) {
                Ok(0) => return Ok(None),
                Ok(n) => self.frames.push(&buf[..n]),
                Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                    return Err(Error::Timeout);
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::io(e)),
            }
        }
    }

    /// Sends a request (its id is set here) and waits for its answer. A refusal of the request is
    /// `Err(Error::Refused)`; live updates that came meanwhile wait in [`Client::next_event`].
    pub fn request(&mut self, mut up: AdminUp) -> Result<AdminDown, Error> {
        let mut retried = false;
        loop {
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1).max(1);
            set_id(&mut up, id);
            self.pace.take();
            self.send(&up)?;
            self.reads = self.reads.saturating_add(1);
            let until = Instant::now() + ANSWER_WAIT;
            let answer = loop {
                let m = self.recv_until(until)?.ok_or(Error::Closed)?;
                match (answer_id(&m), m) {
                    (None, AdminDown::Event(e)) => self.events.push_back(e),
                    (None, other) => return Err(Error::Protocol(format!("an unasked message: {other:?}"))),
                    (Some(None), AdminDown::Refused { why, .. }) => return Err(Error::Refused(why)),
                    (Some(Some(got)), m) if got == id => break m,
                    (Some(_), m) => return Err(Error::Protocol(format!("an answer to another request: {m:?}"))),
                }
            };
            match answer {
                AdminDown::Refused { why: AdminRefusal::RateLimited { limit: Limit::Requests, secs }, .. }
                    if !retried =>
                {
                    retried = true;
                    std::thread::sleep(Duration::from_secs(u64::from(secs.clamp(1, 5))));
                    self.pace = Pace { have: 0.0, at: Instant::now() };
                }
                AdminDown::Refused { why, .. } => return Err(Error::Refused(why)),
                a => return Ok(a),
            }
        }
    }

    /// The next live update: one already received, else one that comes within `wait` (None: none came).
    pub fn next_event(&mut self, wait: Duration) -> Result<Option<AdminEvent>, Error> {
        if let Some(e) = self.events.pop_front() {
            return Ok(Some(e));
        }
        match self.recv_until(Instant::now() + wait) {
            Ok(Some(AdminDown::Event(e))) => Ok(Some(e)),
            Ok(Some(AdminDown::Refused { id: None, why })) => Err(Error::Refused(why)),
            Ok(Some(other)) => Err(Error::Protocol(format!("an unasked message: {other:?}"))),
            Ok(None) => Err(Error::Closed),
            Err(Error::Timeout) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Ends the session politely.
    pub fn bye(mut self) {
        let _ = self.send(&AdminUp::Bye);
    }

    // -----------------------------------------------------------------------------------------------------------------
    // Typed requests.

    pub fn status(&mut self) -> Result<Health, Error> {
        match self.request(AdminUp::Status { id: 0 })? {
            AdminDown::Status { health, .. } => Ok(health),
            a => Err(unexpected(a)),
        }
    }

    pub fn subscribe(&mut self, topics: u8) -> Result<u8, Error> {
        match self.request(AdminUp::Subscribe { id: 0, topics })? {
            AdminDown::Subscribed { topics, .. } => Ok(topics),
            a => Err(unexpected(a)),
        }
    }

    /// Every page of a list: `ask(from, n)` builds the request, `take` splits its answer into (total, rows).
    fn all_pages<T>(
        &mut self,
        n: usize,
        ask: impl Fn(u32, u8) -> AdminUp,
        take: impl Fn(AdminDown) -> Option<(u32, Vec<T>)>,
    ) -> Result<Vec<T>, Error> {
        let mut out = Vec::new();
        for _ in 0..MAX_PAGES {
            let from = u32::try_from(out.len()).unwrap_or(u32::MAX);
            let a = self.request(ask(from, n as u8))?;
            let Some((total, rows)) = take(a.clone()) else { return Err(unexpected(a)) };
            let got = rows.len();
            out.extend(rows);
            if got < n || out.len() >= total as usize || got == 0 {
                break;
            }
        }
        Ok(out)
    }

    pub fn sessions(&mut self) -> Result<Vec<SessionRow>, Error> {
        self.all_pages(
            limits::SESSIONS_PAGE,
            |from, n| AdminUp::Sessions { id: 0, from, n },
            |a| match a {
                AdminDown::Sessions { total, rows, .. } => Some((total, rows)),
                _ => None,
            },
        )
    }

    pub fn players(&mut self, filter: &PlayerFilter) -> Result<Vec<PlayerRow>, Error> {
        self.all_pages(
            limits::PLAYERS_PAGE,
            |from, n| AdminUp::Players { id: 0, from, n, filter: filter.clone() },
            |a| match a {
                AdminDown::Players { total, rows, .. } => Some((total, rows)),
                _ => None,
            },
        )
    }

    pub fn player(&mut self, target: Target) -> Result<PlayerDetail, Error> {
        match self.request(AdminUp::Player { id: 0, target })? {
            AdminDown::Player { detail, .. } => Ok(detail),
            a => Err(unexpected(a)),
        }
    }

    pub fn bans(&mut self, scope: Option<Scope>) -> Result<Vec<BanRow>, Error> {
        self.all_pages(
            limits::BANS_PAGE,
            |from, n| AdminUp::Bans { id: 0, from, n, scope },
            |a| match a {
                AdminDown::Bans { total, rows, .. } => Some((total, rows)),
                _ => None,
            },
        )
    }

    pub fn mutes(&mut self) -> Result<Vec<MuteRow>, Error> {
        self.all_pages(
            limits::MUTES_PAGE,
            |from, n| AdminUp::Mutes { id: 0, from, n },
            |a| match a {
                AdminDown::Mutes { total, rows, .. } => Some((total, rows)),
                _ => None,
            },
        )
    }

    /// Chat reports; an empty list when the server takes none.
    pub fn reports(&mut self) -> Result<Vec<ReportRow>, Error> {
        let r = self.all_pages(
            limits::REPORTS_PAGE,
            |from, n| AdminUp::Reports { id: 0, from, n },
            |a| match a {
                AdminDown::Reports { total, rows, .. } => Some((total, rows)),
                _ => None,
            },
        );
        match r {
            Err(Error::Refused(AdminRefusal::NoReports)) => Ok(Vec::new()),
            r => r,
        }
    }

    pub fn cases(&mut self, open_only: bool) -> Result<Vec<CaseRow>, Error> {
        self.all_pages(
            limits::CASES_PAGE,
            |from, n| AdminUp::Cases { id: 0, open_only, from, n },
            |a| match a {
                AdminDown::Cases { total, rows, .. } => Some((total, rows)),
                _ => None,
            },
        )
    }

    pub fn case(&mut self, case: u32) -> Result<CaseDetail, Error> {
        match self.request(AdminUp::Case { id: 0, case })? {
            AdminDown::Case { row, reports, history, .. } => Ok(CaseDetail { row, reports, history }),
            a => Err(unexpected(a)),
        }
    }

    /// Up to `last` audit lines, newest first, of one key or all; with the chain's last check and the head's seq.
    pub fn audit(&mut self, last: usize, target: Option<[u8; 32]>) -> Result<AuditPage, Error> {
        let mut rows: Vec<AuditRow> = Vec::new();
        let mut head_seq = 0;
        let mut checked = None;
        let mut before = None;
        for _ in 0..MAX_PAGES {
            if rows.len() >= last {
                break;
            }
            let n = (last - rows.len()).min(limits::AUDIT_PAGE);
            match self.request(AdminUp::Audit { id: 0, before_seq: before, n: n as u8, target })? {
                AdminDown::Audit { rows: page, head_seq: h, checked: c, .. } => {
                    if before.is_none() {
                        head_seq = h;
                        checked = c;
                    }
                    let got = page.len();
                    before = page.last().map(|r| r.seq);
                    rows.extend(page);
                    if got < n || before.is_none_or(|b| b <= 1) {
                        break;
                    }
                }
                a => return Err(unexpected(a)),
            }
        }
        Ok(AuditPage { rows, head_seq, checked })
    }

    pub fn audit_verify(&mut self) -> Result<AuditCheck, Error> {
        match self.request(AdminUp::AuditVerify { id: 0 })? {
            AdminDown::AuditChecked { check, .. } => Ok(check),
            a => Err(unexpected(a)),
        }
    }

    pub fn keys(&mut self) -> Result<Vec<KeyRow>, Error> {
        match self.request(AdminUp::Keys { id: 0 })? {
            AdminDown::Keys { rows, .. } => Ok(rows),
            a => Err(unexpected(a)),
        }
    }

    /// An action (`Kick`, `Mute`, `Unmute`, `Ban`, `Unban`, `Undo`, `CaseNote`): its `Done`.
    pub fn act(&mut self, up: AdminUp) -> Result<Done, Error> {
        match self.request(up)? {
            AdminDown::Done { action, undo_until_ms, affected, .. } => Ok(Done { action, undo_until_ms, affected }),
            a => Err(unexpected(a)),
        }
    }
}

fn unexpected(a: AdminDown) -> Error {
    Error::Protocol(format!("an answer of the wrong kind: {a:?}"))
}

/// An action's result.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Done {
    pub action: u64,
    pub undo_until_ms: u64,
    pub affected: u16,
}

/// One case in detail.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CaseDetail {
    pub row: CaseRow,
    pub reports: Vec<ReportRow>,
    pub history: Vec<AuditRow>,
}

/// Audit lines, newest first.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AuditPage {
    pub rows: Vec<AuditRow>,
    pub head_seq: u64,
    pub checked: Option<AuditCheck>,
}

/// Opens a local socket after checking it and its folder ([`crate::folder::client_problem`]).
#[cfg(unix)]
pub fn open_socket(path: &Path) -> Result<Box<dyn Stream>, Error> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let cannot = |why: String| Error::Connect(format!("the admin socket {}: {why}", path.display()));
    let sm = std::fs::symlink_metadata(path).map_err(|e| {
        cannot(if e.kind() == io::ErrorKind::NotFound {
            "there is none (is the server running, with its admin socket on?)".into()
        } else {
            e.to_string()
        })
    })?;
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let dm = std::fs::symlink_metadata(dir).map_err(|e| cannot(format!("its folder: {e}")))?;
    let folder = crate::folder::FolderFacts {
        symlink: dm.file_type().is_symlink(),
        dir: dm.is_dir(),
        uid: dm.uid(),
        mode: dm.mode(),
    };
    let sock = crate::folder::SocketFacts { socket: sm.file_type().is_socket(), uid: sm.uid() };
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    if let Some(why) = crate::folder::client_problem(&folder, &sock, me) {
        return Err(cannot(format!("not used: {why}")));
    }
    let s = std::os::unix::net::UnixStream::connect(path).map_err(|e| {
        cannot(match e.kind() {
            io::ErrorKind::PermissionDenied => {
                "permission denied (your user is not the server's, nor in its admin-group or admin-watch-group)".into()
            }
            io::ErrorKind::ConnectionRefused => "nothing answers on it (the server has stopped)".into(),
            _ => e.to_string(),
        })
    })?;
    Ok(Box::new(s))
}

/// Windows has no admin socket in this version (a named pipe comes later, #1079): the key way (a later part) is how a
/// Windows PC reaches a server.
#[cfg(not(unix))]
pub fn open_socket(path: &Path) -> Result<Box<dyn Stream>, Error> {
    Err(Error::Connect(format!(
        "the admin socket {}: this system has no admin socket yet; use an operator key (a later version)",
        path.display()
    )))
}

#[cfg(test)]
mod default_port_tests {
    use super::*;

    fn way(addr: &str) -> RemoteWay {
        RemoteWay { addr: addr.into(), pin: vec![0; 16], key: PathBuf::new() }
    }

    #[test]
    fn the_remote_address_may_leave_the_port_out() {
        for (typed, want) in [
            ("203.0.113.5", "203.0.113.5:27020"),
            ("203.0.113.5:27040", "203.0.113.5:27040"),
            ("[2001:db8::1]", "[2001:db8::1]:27020"),
            ("2001:db8::1", "[2001:db8::1]:27020"),
            ("[2001:db8::1]:9", "[2001:db8::1]:9"),
        ] {
            assert_eq!(way(typed).resolve().unwrap().to_string(), want, "{typed}");
        }
    }
}
