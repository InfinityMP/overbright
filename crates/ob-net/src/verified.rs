//! Verified play (0.12), the transport side: a client that connects to a verified-play server, signs in with the
//! player's key ([`crate::player_key`]) and submits run files, and the helpers the server uses to check a sign-in.
//! The messages and the signed bytes are `ob_net_proto::verified`.
//!
//! Nothing here opens a socket until [`connect`] is called.

use crate::player_key::{PlayerKey, verify};
use crate::{LinkProfile, NetError, tls};
use ob_net_proto::FrameReader;
use ob_net_proto::codec::{decode_control, encode_control};
use ob_net_proto::verified::*;
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::time::Duration;

/// Why a verified-play call failed.
#[derive(Debug)]
pub enum VpError {
    /// The connection failed or ended.
    Net(NetError),
    /// The server said no.
    Refused(VpRefusal),
    /// The server sent something this client does not expect.
    Protocol(&'static str),
    /// The server answers, but not verified play (#991): its handshake has no protocol in common with this one (a lobby
    /// or world server without challenges, a meeting server).
    NotOffered,
}

impl std::fmt::Display for VpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            VpError::Net(e) => write!(f, "{e}"),
            VpError::Refused(r) => write!(f, "the server refused: {}", refusal_words(r)),
            VpError::Protocol(w) => write!(f, "the server broke the protocol: {w}"),
            VpError::NotOffered => write!(f, "This server has no challenges."),
        }
    }
}

impl std::error::Error for VpError {}

impl From<NetError> for VpError {
    fn from(e: NetError) -> Self {
        VpError::Net(e)
    }
}

/// The plain words of a refusal (the launcher and the game show them).
pub fn refusal_words(r: &VpRefusal) -> String {
    match r {
        VpRefusal::Version { server } => {
            if *server > VERIFIED_VERSION {
                "the server is newer than this game; update the game".into()
            } else {
                "the server is older than this game; ask its operator to update it".into()
            }
        }
        VpRefusal::BadSignature => "your key's signature did not check out".into(),
        VpRefusal::OutOfOrder => "a message came out of order".into(),
        VpRefusal::TooLarge { max } => format!("the run is larger than this server takes ({max} bytes)"),
        VpRefusal::SlowDown { retry_ms } => format!("too many requests; try again in {} s", retry_ms.div_ceil(1000)),
        VpRefusal::HashMismatch => "the run arrived damaged".into(),
        VpRefusal::NotARun => "that is not a run file".into(),
        VpRefusal::Full => "the server keeps no more runs for you".into(),
        VpRefusal::UnknownTrial => "the server has no such trial open now".into(),
        VpRefusal::NoAttempt => "the run was not recorded as an attempt at one of this server's trials".into(),
        VpRefusal::AttemptUnknown => "the run's attempt is not one this server gave you".into(),
        VpRefusal::AttemptUsed => "the run's attempt was already used".into(),
        VpRefusal::AttemptExpired => "the run's attempt is over (a daily run's attempt ends with its day)".into(),
        VpRefusal::NotTheTrial { why } => format!("the run is not the trial: {why}"),
        VpRefusal::NoGhost => "the server has no ghost of that run".into(),
        VpRefusal::Banned => "the server's operator has banned this key".into(),
    }
}

/// The 32 bytes both ends of `conn` export for the sign-in ([`SIGN_IN_EXPORT_LABEL`]): unique to this TLS session.
pub fn export_sign_in(conn: &quinn::Connection) -> Result<[u8; 32], NetError> {
    let mut out = [0u8; 32];
    conn.export_keying_material(&mut out, SIGN_IN_EXPORT_LABEL, b"")
        .map_err(|_| NetError::Tls("no session key".into()))?;
    Ok(out)
}

/// The server's check of a sign-in: `sig` is `key`'s signature over [`sign_in_message`] with this connection's
/// export, this server's certificate hash and the nonce it sent.
pub fn check_sign_in(
    export: &[u8; 32],
    server_cert_hash: &[u8; 32],
    nonce: &[u8; 32],
    key: &[u8; 32],
    sig: &Signature,
) -> bool {
    verify(key, &sign_in_message(export, server_cert_hash, nonce, key), &sig.to_bytes())
}

/// The server's check of a submission's signature ([`run_message`]).
pub fn check_run(server_cert_hash: &[u8; 32], key: &[u8; 32], run_hash: &[u8; 32], size: u32, sig: &Signature) -> bool {
    verify(key, &run_message(server_cert_hash, run_hash, size), &sig.to_bytes())
}

/// Reads the next frame's payload from `recv` (bytes already read wait in `reader`; it never holds more than one
/// frame's worth, [`ob_net_proto::MAX_CONTROL`]). `Ok(None)`: the stream ended.
pub async fn read_frame(
    recv: &mut quinn::RecvStream,
    reader: &mut FrameReader,
    wait: Duration,
) -> Result<Option<Vec<u8>>, &'static str> {
    let mut buf = [0u8; 2048];
    loop {
        match reader.next_frame() {
            Ok(Some(p)) => return Ok(Some(p)),
            Ok(None) => {}
            Err(_) => return Err("oversized frame"),
        }
        match tokio::time::timeout(wait, recv.read(&mut buf)).await {
            Err(_) => return Err("timed out"),
            Ok(Err(_)) | Ok(Ok(None)) => return Ok(None),
            Ok(Ok(Some(n))) => reader.push(&buf[..n]),
        }
    }
}

/// A connection to a verified-play server, its challenge read.
pub struct VpConnection {
    endpoint: quinn::Endpoint,
    conn: quinn::Connection,
    send: quinn::SendStream,
    recv: quinn::RecvStream,
    reader: FrameReader,
    cert_hash: [u8; 32],
    nonce: [u8; 32],
    max_run: u32,
    wait: Duration,
}

/// What [`VpConnection::submit_run`] got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RunReceipt {
    /// The run's SHA-256: its name on the server.
    pub hash: [u8; 32],
    /// False: the server had these bytes already.
    pub new: bool,
}

/// Whether a handshake failed because the server offers none of the client's protocols: the TLS alert
/// `no_application_protocol` (120), which QUIC carries as the crypto error 0x178.
fn no_common_protocol(e: &quinn::ConnectionError) -> bool {
    const NO_APPLICATION_PROTOCOL: u8 = 120;
    matches!(e, quinn::ConnectionError::ConnectionClosed(c) if c.error_code == quinn::TransportErrorCode::crypto(NO_APPLICATION_PROTOCOL))
}

/// Connects to the verified-play server at `addr` (with `pin`, only the certificate with that fingerprint is
/// accepted), says hello and reads its challenge. Call it inside a tokio runtime. The connection's QUIC idle time is
/// [`crate::IDLE_TIMEOUT`], or a test process's own ([`crate::set_test_idle`]): QUIC takes the shorter of the two ends'
/// idle times, so a test that gives its server patience must give its clients the same or a stall of its process still
/// ends their connections.
pub async fn connect(
    addr: SocketAddr,
    pin: Option<[u8; crate::FINGERPRINT_LEN]>,
    link: Option<LinkProfile>,
    wait: Duration,
) -> Result<VpConnection, VpError> {
    connect_idle(addr, pin, link, wait, crate::idle_now()).await
}

/// [`connect`] with the connection's QUIC idle time set to `idle` (tests that run both ends in one process on a machine
/// that may not run it for a while; the server's own idle time must allow it too).
pub async fn connect_idle(
    addr: SocketAddr,
    pin: Option<[u8; crate::FINGERPRINT_LEN]>,
    link: Option<LinkProfile>,
    wait: Duration,
    idle: Duration,
) -> Result<VpConnection, VpError> {
    crate::note_attempt();
    let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
    let bind: SocketAddr = if addr.is_ipv6() { "[::]:0".parse().unwrap() } else { "0.0.0.0:0".parse().unwrap() };
    let socket = crate::link::wrap_socket(std::net::UdpSocket::bind(bind).map_err(NetError::from)?, link, &*runtime)
        .map_err(NetError::from)?;
    let mut endpoint =
        quinn::Endpoint::new_with_abstract_socket(crate::relay::endpoint_config(), None, socket, runtime)
            .map_err(NetError::from)?;
    endpoint.set_default_client_config(tls::verified_client_config(pin, idle)?);
    let connecting = endpoint.connect(addr, tls::SERVER_NAME).map_err(|e| NetError::Connect(e.to_string()))?;
    let conn = match tokio::time::timeout(wait, connecting).await {
        Ok(Ok(c)) => c,
        Ok(Err(e)) if no_common_protocol(&e) => return Err(VpError::NotOffered),
        Ok(Err(e)) => return Err(NetError::Connect(e.to_string()).into()),
        Err(_) => return Err(NetError::Connect("timed out".into()).into()),
    };
    let cert = crate::pake::peer_cert(&conn).ok_or(VpError::Protocol("no certificate"))?;
    let (send, recv) = match tokio::time::timeout(wait, conn.open_bi()).await {
        Ok(Ok(s)) => s,
        _ => return Err(NetError::Connect("no stream".into()).into()),
    };
    let mut c = VpConnection {
        endpoint,
        conn,
        send,
        recv,
        reader: FrameReader::new(),
        cert_hash: tls::cert_hash(&cert),
        nonce: [0; 32],
        max_run: 0,
        wait,
    };
    c.send(&VpUp::Hello { version: VERIFIED_VERSION }).await?;
    match c.recv().await? {
        VpDown::Challenge { version, nonce, max_run } if version == VERIFIED_VERSION => {
            c.nonce = nonce;
            c.max_run = max_run;
            Ok(c)
        }
        VpDown::Challenge { version, .. } => Err(VpError::Refused(VpRefusal::Version { server: version })),
        VpDown::Refused(r) => Err(VpError::Refused(r)),
        _ => Err(VpError::Protocol("no challenge")),
    }
}

impl VpConnection {
    /// The SHA-256 of the certificate the server showed: the key store picks the player's key by it.
    pub fn server_cert_hash(&self) -> [u8; 32] {
        self.cert_hash
    }

    /// The server's cap on a run's size, bytes.
    pub fn max_run(&self) -> u32 {
        self.max_run
    }

    /// The QUIC connection (tests).
    pub fn connection(&self) -> &quinn::Connection {
        &self.conn
    }

    /// The bytes [`Self::sign_in`] signs on this connection.
    pub fn sign_in_message(&self, key: &[u8; 32]) -> Result<Vec<u8>, VpError> {
        Ok(sign_in_message(&export_sign_in(&self.conn)?, &self.cert_hash, &self.nonce, key))
    }

    /// Sends one message.
    pub async fn send(&mut self, m: &VpUp) -> Result<(), VpError> {
        let f = encode_control(m).map_err(|_| VpError::Protocol("message too long"))?;
        self.send.write_all(&f).await.map_err(|e| match e {
            // The reason the connection ended (timed out, closed by the server and its code, reset), not only that it did.
            quinn::WriteError::ConnectionLost(why) => NetError::Connect(format!("connection lost: {why}")),
            e => NetError::Connect(e.to_string()),
        })?;
        Ok(())
    }

    /// Reads one message.
    pub async fn recv(&mut self) -> Result<VpDown, VpError> {
        match read_frame(&mut self.recv, &mut self.reader, self.wait).await {
            Ok(Some(p)) => decode_control::<VpDown>(&p).map_err(|_| VpError::Protocol("malformed message")),
            Ok(None) => Err(NetError::Connect("the server closed the connection".into()).into()),
            Err(w) => Err(VpError::Protocol(w)),
        }
    }

    /// Signs in with `key` under the display name `name`. Ok(true): the server had not seen this key before.
    pub async fn sign_in(&mut self, key: &PlayerKey, name: &str) -> Result<bool, VpError> {
        let public = key.public();
        let sig = Signature::from_bytes(&key.sign(&self.sign_in_message(&public)?));
        self.send(&VpUp::SignIn { key: public, name: name.into(), sig }).await?;
        match self.recv().await? {
            VpDown::SignedIn { new_player } => Ok(new_player),
            VpDown::Refused(r) => Err(VpError::Refused(r)),
            _ => Err(VpError::Protocol("no answer to the sign-in")),
        }
    }

    /// Submits a run file signed with `key` (the key signed in with). A refusal leaves the connection usable.
    pub async fn submit_run(&mut self, key: &PlayerKey, run: &[u8]) -> Result<RunReceipt, VpError> {
        let size = u32::try_from(run.len()).map_err(|_| VpError::Refused(VpRefusal::TooLarge { max: self.max_run }))?;
        let hash: [u8; 32] = Sha256::digest(run).into();
        let sig = Signature::from_bytes(&key.sign(&run_message(&self.cert_hash, &hash, size)));
        self.send(&VpUp::SubmitRun { size, hash, sig }).await?;
        match self.recv().await? {
            VpDown::SendRun => {}
            VpDown::RunStored { hash: h, new } if h == hash => return Ok(RunReceipt { hash, new }),
            VpDown::Refused(r) => return Err(VpError::Refused(r)),
            _ => return Err(VpError::Protocol("no answer to the submission")),
        }
        for part in run.chunks(RUN_PART) {
            self.send(&VpUp::RunPart(part.to_vec())).await?;
        }
        match self.recv().await? {
            VpDown::RunStored { hash: h, new } if h == hash => Ok(RunReceipt { hash, new }),
            VpDown::Refused(r) => Err(VpError::Refused(r)),
            _ => Err(VpError::Protocol("no receipt for the run")),
        }
    }

    /// One request, one answer (a refusal is an error).
    async fn ask(&mut self, m: &VpUp) -> Result<VpDown, VpError> {
        self.send(m).await?;
        match self.recv().await? {
            VpDown::Refused(r) => Err(VpError::Refused(r)),
            d => Ok(d),
        }
    }

    /// The trials on offer (every page) and the server's day (days since 1970-01-01, UTC).
    pub async fn trials(&mut self) -> Result<(u32, Vec<TrialInfo>), VpError> {
        let mut all = Vec::new();
        loop {
            let from = u16::try_from(all.len()).map_err(|_| VpError::Protocol("too many trials"))?;
            match self.ask(&VpUp::Trials { from }).await? {
                VpDown::TrialList { total, day, trials, .. } => {
                    let done = trials.is_empty() || all.len() + trials.len() >= usize::from(total);
                    all.extend(trials);
                    if done {
                        return Ok((day, all));
                    }
                }
                _ => return Err(VpError::Protocol("no trial list")),
            }
        }
    }

    /// The cars of each class.
    pub async fn classes(&mut self) -> Result<Vec<CarClass>, VpError> {
        match self.ask(&VpUp::Classes).await? {
            VpDown::ClassList(c) => Ok(c),
            _ => Err(VpError::Protocol("no class list")),
        }
    }

    /// An attempt token for `trial` and when it ends (Unix seconds).
    pub async fn start_attempt(&mut self, trial: &str) -> Result<([u8; 32], i64), VpError> {
        match self.ask(&VpUp::StartAttempt { trial: trial.into() }).await? {
            VpDown::Attempt { trial: t, token, expires } if t == trial => Ok((token, expires)),
            _ => Err(VpError::Protocol("no attempt")),
        }
    }

    /// How the run of `hash` fared.
    pub async fn run_status(&mut self, hash: &[u8; 32]) -> Result<RunState, VpError> {
        match self.ask(&VpUp::RunStatus { hash: *hash }).await? {
            VpDown::Status { hash: h, state } if h == *hash => Ok(state),
            _ => Err(VpError::Protocol("no status")),
        }
    }

    /// The whole board of `trial` (every page).
    pub async fn board(&mut self, trial: &str) -> Result<Vec<BoardRow>, VpError> {
        let mut all = Vec::new();
        loop {
            match self.ask(&VpUp::Board { trial: trial.into(), from: all.len() as u32 }).await? {
                VpDown::BoardPage { total, rows, .. } => {
                    let done = rows.is_empty() || all.len() + rows.len() >= total as usize;
                    all.extend(rows);
                    if done {
                        return Ok(all);
                    }
                }
                _ => return Err(VpError::Protocol("no board")),
            }
        }
    }

    /// The ghost of a board's run: its run file with positions only (no inputs).
    pub async fn ghost(&mut self, hash: &[u8; 32]) -> Result<Vec<u8>, VpError> {
        self.send(&VpUp::Ghost { hash: *hash }).await?;
        let mut out = Vec::new();
        loop {
            match self.recv().await? {
                VpDown::GhostPart { hash: h, offset, total, data } if h == *hash && offset as usize == out.len() => {
                    out.extend_from_slice(&data);
                    if out.len() >= total as usize {
                        return Ok(out);
                    }
                }
                VpDown::Refused(r) => return Err(VpError::Refused(r)),
                _ => return Err(VpError::Protocol("a ghost part out of order")),
            }
        }
    }

    /// Asks the server to witness the attempt of `token` (#732): the run's input lines follow with
    /// [`Self::send_inputs`] as they are driven. Ok: the allowance (ms) the server grants the stream.
    pub async fn witness(&mut self, token: &[u8; 32]) -> Result<u32, VpError> {
        match self.ask(&VpUp::Witness { token: *token }).await? {
            VpDown::Watching { token: t, slack_ms } if t == *token => Ok(slack_ms),
            _ => Err(VpError::Protocol("no answer to the witness")),
        }
    }

    /// Sends input lines of the witnessed run (each ended by a newline, at most [`INPUTS_PART`] bytes). Not answered.
    pub async fn send_inputs(&mut self, lines: String) -> Result<(), VpError> {
        self.send(&VpUp::Inputs { lines }).await
    }

    /// Ends the witnessed stream: Ok((kept, why not)).
    pub async fn end_witness(&mut self) -> Result<(bool, String), VpError> {
        match self.ask(&VpUp::WitnessEnd).await? {
            VpDown::WitnessVerdict { kept, note, .. } => Ok((kept, note)),
            _ => Err(VpError::Protocol("no verdict on the witnessed inputs")),
        }
    }

    /// Says goodbye and closes the connection.
    pub async fn close(mut self) {
        let _ = self.send(&VpUp::Bye).await;
        let _ = self.send.finish();
        let _ = tokio::time::timeout(Duration::from_millis(300), self.send.stopped()).await;
        self.conn.close(0u32.into(), b"bye");
        let _ = tokio::time::timeout(Duration::from_millis(300), self.endpoint.wait_idle()).await;
    }
}

/// What the game hands the witness stream ([`stream_witness`]) while it records a trial.
#[derive(Debug)]
pub enum Feed {
    /// One input line of the run, as the run file has it (no newline).
    Line(String),
    /// The run finished: its whole file.
    Finish(Vec<u8>),
}

/// How a witnessed stream ended.
#[derive(Debug)]
pub enum Streamed {
    /// The run finished. `witness`: Ok(()) the server saw the inputs keep pace; Err the reason, in plain words, the run
    /// will not be witnessed (the server's, or the link's).
    Finished { run: Vec<u8>, witness: Result<(), String> },
    /// The feed was dropped without a finish (the trial was left or restarted).
    Abandoned,
}

/// How often the stream sends what the game has driven.
pub const WITNESS_EVERY: Duration = Duration::from_millis(100);

/// The longest one send may take before the stream is given up (the inputs would no longer be in time anyway).
pub const WITNESS_STALL: Duration = Duration::from_secs(10);

/// Tests only: the stall time [`witness_stall`] answers, in milliseconds (0: [`WITNESS_STALL`]).
static TEST_WITNESS_STALL_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Tests only: give every witness stream of this process a longer stall time than [`WITNESS_STALL`] (`None`: back to it).
/// A test with the stream's both ends in one process stops both when the machine does not run the process for over 10 s
/// (a loaded gate), and the stream would give the link up as stalled. The game and the server never call it.
pub fn set_test_witness_stall(stall: Option<Duration>) {
    TEST_WITNESS_STALL_MS.store(stall.map_or(0, |d| d.as_millis() as u64), std::sync::atomic::Ordering::Relaxed);
}

/// The stall time a witness stream gives a send or the end of the stream: [`WITNESS_STALL`] unless a test asked for more.
pub fn witness_stall() -> Duration {
    match TEST_WITNESS_STALL_MS.load(std::sync::atomic::Ordering::Relaxed) {
        0 => WITNESS_STALL,
        ms => Duration::from_millis(ms),
    }
}

/// Streams the attempt's inputs live (#732) on `c` (signed in, [`VpConnection::witness`] answered): the lines `feed`
/// brings are sent every [`WITNESS_EVERY`], until the run finishes; then the stream is ended and the server's verdict
/// read. The caller (the game) never waits on it: the feed is a channel. A link that fails or stalls ends the live
/// stream, but the feed is still read to its finish, so the run is never lost: it comes back with the reason it is not
/// witnessed, to be submitted as a plain verified run.
pub async fn stream_witness(c: &mut VpConnection, feed: &std::sync::mpsc::Receiver<Feed>) -> Streamed {
    use std::sync::mpsc::TryRecvError;
    let mut pending = String::new();
    let mut broken: Option<String> = None;
    let mut last = tokio::time::Instant::now();
    loop {
        let mut finish = None;
        let mut gone = false;
        loop {
            match feed.try_recv() {
                Ok(Feed::Line(l)) => {
                    if broken.is_none() {
                        pending.push_str(&l);
                        pending.push('\n');
                    }
                }
                Ok(Feed::Finish(run)) => {
                    finish = Some(run);
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    gone = true;
                    break;
                }
            }
        }
        if gone {
            return Streamed::Abandoned;
        }
        let due = finish.is_some() || last.elapsed() >= WITNESS_EVERY;
        if broken.is_none() && due && !pending.is_empty() {
            last = tokio::time::Instant::now();
            if let Err(why) = send_lines(c, &mut pending).await {
                broken = Some(why);
                pending.clear();
            }
        }
        if let Some(run) = finish {
            let witness = match broken {
                Some(why) => Err(why),
                None => match tokio::time::timeout(witness_stall(), c.end_witness()).await {
                    Ok(Ok((true, _))) => Ok(()),
                    Ok(Ok((false, why))) => Err(why),
                    Ok(Err(e)) => Err(link_words(&e)),
                    Err(_) => Err("the link to the server stalled".into()),
                },
            };
            return Streamed::Finished { run, witness };
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// Sends `pending` (whole lines) in parts of at most [`INPUTS_PART`] bytes.
async fn send_lines(c: &mut VpConnection, pending: &mut String) -> Result<(), String> {
    while !pending.is_empty() {
        let mut cut = pending.len().min(INPUTS_PART);
        if cut < pending.len() {
            cut = pending[..cut].rfind('\n').map_or(0, |i| i + 1);
            if cut == 0 {
                return Err("an input line longer than a message".into());
            }
        }
        let part: String = pending.drain(..cut).collect();
        match tokio::time::timeout(witness_stall(), c.send_inputs(part)).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return Err(link_words(&e)),
            Err(_) => return Err("the link to the server stalled".into()),
        }
    }
    Ok(())
}

fn link_words(e: &VpError) -> String {
    match e {
        VpError::Refused(r) => format!("the server stopped watching ({})", refusal_words(r)),
        VpError::Net(_) => "the link to the server broke".into(),
        VpError::Protocol(w) => format!("the server broke the protocol ({w})"),
        VpError::NotOffered => "the server does not offer verified play".into(),
    }
}

/// What [`probe`] learned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    /// The server answered and was not asked to sign anyone in.
    Reached { cert: [u8; 32] },
    /// Signed in with the player's key for that server (made now if it was the first use).
    SignedIn { cert: [u8; 32], new_player: bool },
    /// Something answers at that address with another certificate than the pinned one. Nothing was signed in and no
    /// key was made for it.
    CertChanged { seen: [u8; 32] },
}

/// The Online tab's key question for a lobby and world server (#775), whose protocol is the game's own and not
/// the verified-play one that [`probe`] speaks: one handshake on that protocol, the certificate read and the connection
/// closed. Nothing is sent, nothing is signed and no key is made. Blocking: call it from a worker thread. The answers
/// are [`probe`]'s (`Reached`, or `CertChanged` when `pinned` is another certificate).
pub fn probe_game(addr: SocketAddr, pinned: Option<[u8; 32]>, wait: Duration) -> Result<Probe, VpError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| NetError::Connect(e.to_string()))?;
    rt.block_on(async {
        let pin = pinned.map(|c| {
            let mut p = [0u8; crate::FINGERPRINT_LEN];
            p.copy_from_slice(&c[..crate::FINGERPRINT_LEN]);
            p
        });
        let shake = |pin| async move {
            crate::note_attempt();
            let runtime = quinn::default_runtime().ok_or_else(|| NetError::Connect("no async runtime".into()))?;
            let bind: SocketAddr = if addr.is_ipv6() { "[::]:0".parse().unwrap() } else { "0.0.0.0:0".parse().unwrap() };
            let socket = std::net::UdpSocket::bind(bind).map_err(NetError::from)?;
            let mut endpoint = quinn::Endpoint::new(crate::relay::endpoint_config(), None, socket, runtime)
                .map_err(NetError::from)?;
            endpoint.set_default_client_config(tls::game_key_client_config(pin)?);
            let connecting = endpoint.connect(addr, tls::SERVER_NAME).map_err(|e| NetError::Connect(e.to_string()))?;
            let conn = match tokio::time::timeout(wait, connecting).await {
                Ok(Ok(c)) => c,
                Ok(Err(e)) => return Err(VpError::from(NetError::Connect(e.to_string()))),
                Err(_) => return Err(VpError::from(NetError::Connect("timed out".into()))),
            };
            let cert = crate::pake::peer_cert(&conn).ok_or(VpError::Protocol("no certificate"))?;
            conn.close(0u32.into(), b"key question");
            let _ = tokio::time::timeout(Duration::from_millis(300), endpoint.wait_idle()).await;
            Ok::<[u8; 32], VpError>(tls::cert_hash(&cert))
        };
        match shake(pin).await {
            Ok(cert) => Ok(Probe::Reached { cert }),
            Err(e) if pinned.is_some() && !matches!(&e, VpError::Net(NetError::Connect(m)) if m.contains("timed out")) => {
                // Another certificate may be answering: ask without the pin, to tell the player what changed.
                match shake(None).await {
                    Ok(seen) if Some(seen) == pinned => Err(e),
                    Ok(seen) => Ok(Probe::CertChanged { seen }),
                    Err(_) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    })
}

/// A player-facing line for a failure of [`probe`].
pub fn failure_words(e: &VpError, addr: SocketAddr) -> String {
    match e {
        VpError::Net(NetError::Connect(m)) if m.contains("timed out") => {
            format!("No answer from {addr}. Check the address and that the server's UDP port is open.")
        }
        VpError::Net(NetError::Connect(_)) => format!("Could not connect to {addr}."),
        other => other.to_string(),
    }
}

/// The Online page's connection test (blocking: call it from a worker thread). Connects to `addr`; with a pinned
/// certificate hash only that certificate is accepted, and when another one answers the result is
/// [`Probe::CertChanged`] (nothing else happens: no key is made, nothing is signed). With `sign_in` (the key store
/// and the display name) it also makes or loads the key for the certificate the server showed and signs in; without
/// it no key is read or made.
pub fn probe(
    addr: SocketAddr,
    pinned: Option<[u8; 32]>,
    sign_in: Option<(&crate::player_key::KeyStore, &str)>,
    wait: Duration,
) -> Result<Probe, VpError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| NetError::Connect(e.to_string()))?;
    rt.block_on(async {
        let pin = pinned.map(|c| {
            let mut p = [0u8; crate::FINGERPRINT_LEN];
            p.copy_from_slice(&c[..crate::FINGERPRINT_LEN]);
            p
        });
        match connect(addr, pin, None, wait).await {
            Ok(mut c) => {
                let cert = c.server_cert_hash();
                match sign_in {
                    None => {
                        c.close().await;
                        Ok(Probe::Reached { cert })
                    }
                    Some((store, name)) => {
                        let key = store.key_for(&cert)?;
                        let new_player = c.sign_in(&key, name).await;
                        c.close().await;
                        Ok(Probe::SignedIn { cert, new_player: new_player? })
                    }
                }
            }
            Err(e) if pinned.is_some() && !matches!(&e, VpError::Net(NetError::Connect(m)) if m.contains("timed out")) => {
                // Another certificate may be answering: ask without the pin, to tell the player what changed.
                match connect(addr, None, None, wait).await {
                    Ok(c) => {
                        let seen = c.server_cert_hash();
                        c.close().await;
                        if Some(seen) == pinned { Err(e) } else { Ok(Probe::CertChanged { seen }) }
                    }
                    Err(_) => Err(e),
                }
            }
            Err(e) => Err(e),
        }
    })
}

#[cfg(test)]
mod witness_stall_tests {
    use super::*;

    /// The product's stall time is untouched: 10 s, and the test override only changes what `witness_stall` answers.
    #[test]
    fn the_witness_stall_default_is_ten_seconds_and_the_override_is_for_tests() {
        assert_eq!(WITNESS_STALL, Duration::from_secs(10));
        assert_eq!(witness_stall(), WITNESS_STALL);
        set_test_witness_stall(Some(Duration::from_secs(600)));
        assert_eq!(witness_stall(), Duration::from_secs(600));
        set_test_witness_stall(None);
        assert_eq!(witness_stall(), WITNESS_STALL);
        assert_eq!(WITNESS_STALL, Duration::from_secs(10));
    }
}
