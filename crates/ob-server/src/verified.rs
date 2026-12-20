//! `ob-server --verified`: the verified-play server's front door (0.12, #730). Players sign in with their own
//! per-server key and submit run files, which go to the store ([`crate::run_store`]) by content hash. Checking a run
//! by re-simulating it is the verify worker's job (#728); the boards are #733.
//!
//! - [`Session`]: one connection's rules as a plain state machine (fed decoded messages and a clock, returns what
//!   to answer). No sockets: tests drive it directly.
//! - [`VerifiedServer`]: the sessions on QUIC (`ob_net::listen_verified`), one thread, one task per connection.
//!
//! Limits, all in [`VpConfig`]: connections per address (a token bucket, after QUIC proved the address), at once in
//! all and per address; every message a connection sends takes a token (control messages from one bucket, run bytes
//! from a byte bucket of the key); submissions per key; the run size; uploads at once (so held bytes stay bounded);
//! a time limit for the hello, the sign-in and every message after. A connection over its message rate is refused
//! and closed; a key over its submission or byte rate is told to slow down.
//!
//! Stored: the key, the display name, the runs and their signatures (see the store). Not stored: addresses (only the
//! log lines name them, as the operator's logging keeps them), the connection, anything of the game's files.
//!
//! Trials (#733, [`Trials`], docs/developing/trials.md): with them the server lists its time trials and today's daily
//! run, hands out attempt tokens (per key, per trial, single use, ending with their time or day), takes only runs that
//! name such a token and match its trial (free-roam and race runs are refused plainly), and queues each for the verify
//! worker ([`Verifier`]: the locked-down worker pool; a full queue answers "slow down" and gives the attempt back).
//! The worker's report becomes the run's result in the store; a finished identical run that is no copy of another
//! player's run goes on the trial's board and gets a ghost (positions only). Runs left without a result by a stop are
//! queued again at the start and every half minute.

use crate::run_store::{AttemptError, RunResult, RunStore, StoreError, StoreLimits};
use crate::trials::{Catalog, TrialsConfig, check_head, day_of, ghost_of, input_lines, inputs_hash, read_head, same_inputs};
use ob_net::quinn;
use ob_net::verified::{check_run, check_sign_in, export_sign_in, read_frame};
use ob_net::{NetError, ServerIdentity};
use ob_net_proto::codec::{decode_control, encode_control};
use ob_net_proto::verified::*;
use ob_net_proto::{FrameReader, MAX_CONTROL};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The limits of a verified-play server.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VpConfig {
    /// The largest run accepted, bytes (sent in the challenge).
    pub max_run: u32,
    /// Connections one address may start: a burst, then this many a minute.
    pub connect_burst: u32,
    pub connects_per_minute: u32,
    /// Connections open at once, in all and from one address.
    pub max_connections: usize,
    pub max_per_address: usize,
    /// Control messages one connection may send: a burst, then this many a minute.
    pub message_burst: u32,
    pub messages_per_minute: u32,
    /// Runs one key may submit: a burst, then this many an hour.
    pub submit_burst: u32,
    pub submits_per_hour: u32,
    /// Run bytes one key may send an hour (the burst is two of the largest runs).
    pub bytes_per_hour: u64,
    /// Runs being received at once, in all (each holds up to `max_run` bytes in memory).
    pub max_uploads: usize,
    /// Time for the QUIC handshake, the hello and the sign-in.
    pub sign_in_timeout: Duration,
    /// Longest silence between two messages of a signed-in connection.
    pub idle_timeout: Duration,
    /// The QUIC idle time of the connections (the endpoint's; a client's own must allow it too). Tests that run a
    /// client and the server in one process raise it, so a machine that does not run the process for a few seconds
    /// does not close every connection.
    pub quic_idle: Duration,
    /// The store's caps.
    pub store: StoreLimits,
    /// Retention (#735): players not seen for this many days, and submissions older than it, are deleted with their
    /// runs. 0: keep everything until deleted by hand.
    pub retain_days: u32,
    /// Witnessed runs (#732): how far the live inputs may stray from the server's clock.
    pub witness: crate::witness::Rules,
    /// `Inputs` messages one connection may send: a burst, then this many a minute (apart from the other messages: the
    /// game sends about ten a second while it drives).
    pub inputs_burst: u32,
    pub inputs_per_minute: u32,
    /// Finished witnessed streams kept for their run's submission, at most (the oldest go first).
    pub max_witnessed: usize,
}

impl Default for VpConfig {
    fn default() -> Self {
        Self {
            max_run: 4 * 1024 * 1024,
            connect_burst: 10,
            connects_per_minute: 30,
            max_connections: 1024,
            max_per_address: 8,
            message_burst: 40,
            messages_per_minute: 240,
            submit_burst: 10,
            submits_per_hour: 60,
            bytes_per_hour: 64 * 1024 * 1024,
            max_uploads: 32,
            sign_in_timeout: Duration::from_secs(10),
            idle_timeout: Duration::from_secs(60),
            quic_idle: ob_net::IDLE_TIMEOUT,
            store: StoreLimits::default(),
            retain_days: DEFAULT_RETAIN_DAYS,
            witness: crate::witness::Rules::default(),
            inputs_burst: 200,
            inputs_per_minute: 1800,
            max_witnessed: 4096,
        }
    }
}

/// How long a server keeps a player's runs and name when nothing sets it: 12 months (`--retain-days`).
pub const DEFAULT_RETAIN_DAYS: u32 = 365;

/// An attempt that ended unused is dropped from the store after this many days.
const STALE_ATTEMPT_DAYS: i64 = 7;

/// Store work (every message that reads or writes the store) the server holds at once, in all. Past it a message is
/// refused with "slow down" instead of waiting: a store that stalls (a disk that does not finish a commit) cannot grow
/// the threads or the memory of the server.
const MAX_STORE_JOBS: usize = 64;

/// How long a connection that is ending waits for the peer to acknowledge the last answer (a refusal) before it closes.
const CLOSE_GRACE: Duration = Duration::from_secs(5);

/// How long a status query waits for a store that is busy before it answers "not yet": the player asks again.
const STATUS_STORE_WAIT: Duration = Duration::from_millis(1500);

/// A token bucket: `tokens` up to `burst`, refilled at `per_us` a microsecond.
#[derive(Clone, Copy, Debug)]
struct Bucket {
    tokens: f64,
    at_us: u64,
}

impl Bucket {
    fn full(burst: f64, now_us: u64) -> Self {
        Self { tokens: burst, at_us: now_us }
    }

    /// Takes `n` tokens; Err with the microseconds until there would be enough.
    fn take(&mut self, n: f64, burst: f64, per_us: f64, now_us: u64) -> Result<(), u64> {
        self.tokens = (self.tokens + now_us.saturating_sub(self.at_us) as f64 * per_us).min(burst);
        self.at_us = now_us;
        if self.tokens >= n {
            self.tokens -= n;
            Ok(())
        } else {
            Err((((n - self.tokens) / per_us).ceil() as u64).max(1))
        }
    }
}

/// Buckets by key (address or player), forgetting full ones when there are many.
struct Buckets<K>(HashMap<K, Bucket>);

impl<K: std::hash::Hash + Eq> Buckets<K> {
    fn new() -> Self {
        Self(HashMap::new())
    }

    fn take(&mut self, k: K, n: f64, burst: f64, per_us: f64, now_us: u64) -> Result<(), u64> {
        if self.0.len() > 16_384 {
            self.0.retain(|_, b| b.tokens + now_us.saturating_sub(b.at_us) as f64 * per_us < burst);
        }
        self.0.entry(k).or_insert_with(|| Bucket::full(burst, now_us)).take(n, burst, per_us, now_us)
    }
}

fn per_minute(n: u32) -> f64 {
    n as f64 / 60.0e6
}

fn per_hour(n: f64) -> f64 {
    n / 3600.0e6
}

fn retry_ms(us: u64) -> u32 {
    us.div_ceil(1000).min(u32::MAX as u64) as u32
}

/// Re-simulates runs off the server's threads: the locked-down worker pool, or a stand-in in tests.
pub trait Verifier: Send + Sync {
    /// Queues `run` to be verified under the gameplay `settings`; `done` gets the report on another thread. False: the
    /// queue is full (nothing was queued).
    fn queue(&self, run: Vec<u8>, settings: String, done: Box<dyn FnOnce(ob_verify::Report) + Send>) -> bool;
}

impl Verifier for ob_verify_worker::pool::Pool {
    fn queue(&self, run: Vec<u8>, settings: String, done: Box<dyn FnOnce(ob_verify::Report) + Send>) -> bool {
        self.submit_settings(run, settings, move |v| {
            if !v.log.is_empty() {
                log::debug!("verify worker: {}", v.log.trim_end());
            }
            if v.sandbox.iter().any(|w| w.contains("missing") || w.contains("not")) {
                log::warn!("verify worker sandbox: {}", v.sandbox.join("; "));
            }
            done(v.report)
        })
        .is_ok()
    }
}

/// A server's trials: what it offers, its limits and who verifies.
pub struct Trials {
    pub catalog: Catalog,
    pub config: TrialsConfig,
    pub verifier: Arc<dyn Verifier>,
}

/// The server's clock (Unix seconds); tests set their own.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

/// The verify worker's report on an attempt run, into the store: the result (a finished identical run is verified,
/// with its time, unless its inputs are another player's earlier run), and a verified run's ghost.
fn finish(
    store: &Mutex<RunStore>,
    cfg: &TrialsConfig,
    hash: &[u8; 32],
    trial: &str,
    text: &str,
    report: &ob_verify::Report,
    now: i64,
) {
    let mut root_hash = [0u8; 32];
    if let Some(r) = report.root {
        root_hash[..8].copy_from_slice(&r.to_le_bytes());
    }
    let mut res = RunResult { verified: false, value: None, root_hash, note: String::new() };
    match (&report.verdict, &report.outcome) {
        (ob_verify::Verdict::Identical, Some(o)) if o.finished && o.time.is_some_and(|t| t.is_finite() && t > 0.0) => {
            res.verified = true;
            res.value = o.time.map(|t| (f64::from(t) * 1000.0).round() as u64);
        }
        (ob_verify::Verdict::Identical, _) => {
            res.note = "re-simulated from its inputs: identical, but the run did not finish the trial".into();
        }
        (v, _) => res.note = v.words(),
    }
    if res.verified {
        // A copy: the same inputs as another player's earlier verified run, or nearly the same tick by tick.
        let copied = (|| -> Result<Option<String>, StoreError> {
            let Some((player, _, inputs, seq)) = lock(store).attempt_of_run(hash)? else { return Ok(None) };
            if lock(store).inputs_taken(&inputs, &player, seq)? {
                return Ok(Some("its inputs are another player's earlier run (a copy)".into()));
            }
            let rivals = lock(store).rivals(trial, &player, seq, cfg.copy_compare)?;
            let mine = input_lines(text);
            for body in rivals {
                let other = String::from_utf8_lossy(&body);
                let share = same_inputs(&mine, &input_lines(&other));
                if share >= cfg.copy_share {
                    return Ok(Some(format!(
                        "{:.0}% of its inputs are another player's earlier run (a copy)",
                        share * 100.0
                    )));
                }
            }
            Ok(None)
        })();
        match copied {
            Ok(None) => {}
            Ok(Some(why)) => {
                res.verified = false;
                res.value = None;
                res.note = why;
            }
            Err(e) => log::error!("verified play: {e}"),
        }
    }
    let mut st = lock(store);
    if let Err(e) = st.put_result(hash, &res, now) {
        log::error!("verified play: {e}");
    }
    if res.verified
        && let Err(e) = st.put_ghost(hash, ghost_of(text).as_bytes())
    {
        log::error!("verified play: {e}");
    }
    log::info!(
        "verified play: run {} of {trial}: {}",
        hex8(hash),
        if res.verified { format!("verified, {} ms", res.value.unwrap_or(0)) } else { res.note.clone() }
    );
}

fn hex8(h: &[u8]) -> String {
    h.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

/// Plain words cut to what a message carries (no control characters).
fn note(s: &str) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(NOTE_CHARS).collect()
}

/// What all connections share: the store and the limits by address and by key.
pub struct Shared {
    cfg: VpConfig,
    store: Arc<Mutex<RunStore>>,
    trials: Option<Trials>,
    clock: Clock,
    inflight: Arc<Mutex<HashSet<[u8; 32]>>>,
    attempts: Mutex<Buckets<[u8; 32]>>,
    ghost_bytes: Mutex<Buckets<[u8; 32]>>,
    cert_hash: [u8; 32],
    connects: Mutex<Buckets<IpAddr>>,
    open: Mutex<HashMap<IpAddr, usize>>,
    submits: Mutex<Buckets<[u8; 32]>>,
    bytes: Mutex<Buckets<[u8; 32]>>,
    uploads: std::sync::atomic::AtomicUsize,
    /// Store work with a blocking thread now ([`MAX_STORE_JOBS`] at most).
    store_jobs: std::sync::atomic::AtomicUsize,
    /// The requeue sweep and the retention run on a blocking thread, each at most once at a time.
    sweeping: std::sync::atomic::AtomicBool,
    pruning: std::sync::atomic::AtomicBool,
    origin: std::time::Instant,
    /// Finished witnessed streams by attempt token, waiting for their run (#732): the key, what the stream left, when
    /// it ended (`now_us`). In memory only: a restart forgets them, and their runs are then verified, not witnessed.
    witnessed: Mutex<HashMap<[u8; 32], ([u8; 32], crate::witness::Witnessed, u64)>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

impl Shared {
    /// The shared state of a server whose certificate has the SHA-256 `cert_hash`.
    pub fn new(cfg: VpConfig, store: RunStore, cert_hash: [u8; 32]) -> Self {
        Self {
            cfg,
            store: Arc::new(Mutex::new(store)),
            trials: None,
            clock: Arc::new(unix_now),
            inflight: Arc::new(Mutex::new(HashSet::new())),
            attempts: Mutex::new(Buckets::new()),
            ghost_bytes: Mutex::new(Buckets::new()),
            cert_hash,
            connects: Mutex::new(Buckets::new()),
            open: Mutex::new(HashMap::new()),
            submits: Mutex::new(Buckets::new()),
            bytes: Mutex::new(Buckets::new()),
            uploads: std::sync::atomic::AtomicUsize::new(0),
            store_jobs: std::sync::atomic::AtomicUsize::new(0),
            sweeping: std::sync::atomic::AtomicBool::new(false),
            pruning: std::sync::atomic::AtomicBool::new(false),
            origin: std::time::Instant::now(),
            witnessed: Mutex::new(HashMap::new()),
        }
    }

    /// With trials.
    pub fn with_trials(mut self, trials: Option<Trials>) -> Self {
        self.trials = trials;
        self
    }

    /// With another clock (tests).
    pub fn with_clock(mut self, clock: Clock) -> Self {
        self.clock = clock;
        self
    }

    /// The server's time (Unix seconds).
    pub fn unix_now(&self) -> i64 {
        (self.clock)()
    }

    /// The retention timers (#735): what is past `retain_days` goes. Called at the start and every hour. Returns what
    /// was removed.
    pub fn prune(&self) -> crate::run_store::Deleted {
        let days = i64::from(self.cfg.retain_days);
        if days == 0 {
            return Default::default();
        }
        let now = self.unix_now();
        let mut st = self.store();
        match st.prune(now - days * 86_400, now - STALE_ATTEMPT_DAYS * 86_400) {
            Ok(d) => {
                if d != Default::default() {
                    log::info!("verified play: retention ({days} days) removed {} players and {} runs", d.players, d.runs);
                    let _ = st.compact();
                }
                d
            }
            Err(e) => {
                log::error!("verified play: {e}");
                Default::default()
            }
        }
    }

    /// The trials, if the server offers them.
    pub fn trials(&self) -> Option<&Trials> {
        self.trials.as_ref()
    }

    /// Runs with the verify worker now.
    pub fn verifying(&self) -> usize {
        lock(&self.inflight).len()
    }

    /// Queues a stored attempt run of `trial` for the verify worker (once: a run already with it is not queued
    /// again). False: the worker's queue is full.
    pub fn queue_run(&self, hash: [u8; 32], trial: &str, body: Vec<u8>) -> bool {
        let Some(t) = &self.trials else { return false };
        let store = self.store.clone();
        let Some(spec) = t.catalog.find(trial) else {
            let res = RunResult {
                verified: false,
                value: None,
                root_hash: [0; 32],
                note: "the server no longer offers this trial".into(),
            };
            let _ = lock(&store).put_result(&hash, &res, self.unix_now());
            return true;
        };
        if !lock(&self.inflight).insert(hash) {
            return true;
        }
        let inflight = self.inflight.clone();
        let (cfg, clock, trial) = (t.config, self.clock.clone(), trial.to_string());
        let text = String::from_utf8(body.clone()).unwrap_or_default();
        let done = Box::new(move |report: ob_verify::Report| {
            finish(&store, &cfg, &hash, &trial, &text, &report, clock());
            lock(&inflight).remove(&hash);
        });
        if t.verifier.queue(body, spec.settings, done) {
            true
        } else {
            lock(&self.inflight).remove(&hash);
            false
        }
    }

    /// Queues the attempt runs that have no result and are not with the worker (left by a stop, or past a full
    /// queue), until the queue is full.
    pub fn requeue_pending(&self) {
        if self.trials.is_none() {
            return;
        }
        let pending = match lock(&self.store).pending() {
            Ok(p) => p,
            Err(e) => return log::error!("verified play: {e}"),
        };
        for (hash, trial) in pending {
            if lock(&self.inflight).contains(&hash) {
                continue;
            }
            let Ok(Some(body)) = lock(&self.store).run(&hash) else { continue };
            if !self.queue_run(hash, &trial, body) {
                break;
            }
        }
    }

    /// Microseconds since the server started.
    pub fn now_us(&self) -> u64 {
        self.origin.elapsed().as_micros() as u64
    }

    /// The store, if it comes free within `wait` (a commit that stalls holds it).
    fn store_within(&self, wait: Duration) -> Option<std::sync::MutexGuard<'_, RunStore>> {
        let end = std::time::Instant::now() + wait;
        loop {
            match self.store.try_lock() {
                Ok(g) => return Some(g),
                Err(std::sync::TryLockError::Poisoned(e)) => return Some(e.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) => {}
            }
            if std::time::Instant::now() >= end {
                return None;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The store (tests and the operator's tools read it).
    pub fn store(&self) -> std::sync::MutexGuard<'_, RunStore> {
        lock(&self.store)
    }

    /// Whether a new connection from `ip` may start (its rate, its open count, the total); counts it open when so.
    pub fn admit(&self, ip: IpAddr, now_us: u64) -> bool {
        let ip = ip.to_canonical();
        let c = &self.cfg;
        let mut open = lock(&self.open);
        let total: usize = open.values().sum();
        if total >= c.max_connections || open.get(&ip).copied().unwrap_or(0) >= c.max_per_address {
            return false;
        }
        if lock(&self.connects)
            .take(ip, 1.0, c.connect_burst as f64, per_minute(c.connects_per_minute), now_us)
            .is_err()
        {
            return false;
        }
        *open.entry(ip).or_default() += 1;
        true
    }

    /// A connection admitted by [`Self::admit`] ended.
    pub fn release(&self, ip: IpAddr) {
        let ip = ip.to_canonical();
        let mut open = lock(&self.open);
        if let Some(n) = open.get_mut(&ip) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                open.remove(&ip);
            }
        }
    }

    /// Keeps a finished witnessed stream of `key`'s attempt `token` until its run comes (the oldest go past the cap).
    fn keep_witnessed(&self, token: [u8; 32], key: [u8; 32], w: crate::witness::Witnessed, now_us: u64) {
        let mut m = lock(&self.witnessed);
        if m.len() >= self.cfg.max_witnessed.max(1)
            && let Some(old) = m.iter().min_by_key(|(_, v)| v.2).map(|(k, _)| *k)
        {
            m.remove(&old);
        }
        m.insert(token, (key, w, now_us));
    }

    /// Whether the run `text` of `key`'s attempt `token` is the one whose inputs came live and kept pace. The stream
    /// stays kept: it is used up only once its attempt holds a run ([`Self::forget_witnessed`]). An upload that is then
    /// refused (the same run already in through another connection, a full verify queue) must not take the mark from
    /// the upload that gets the run in.
    fn is_witnessed(&self, token: &[u8; 32], key: &[u8; 32], text: &str) -> bool {
        let m = lock(&self.witnessed);
        let Some((k, w, _)) = m.get(token) else { return false };
        if k != key || w.kept.is_err() {
            return false;
        }
        let (want_ticks, want_digest) = (w.ticks, w.digest);
        drop(m);
        let (ticks, digest) = crate::witness::input_digest(text);
        let same = ticks == want_ticks && digest == want_digest;
        if !same {
            log::info!("verified play: attempt {}: the run's inputs are not the ones that came live", hex8(token));
        }
        same
    }

    /// The attempt `token` holds its run for good (or can hold none): its stream is used up.
    fn forget_witnessed(&self, token: &[u8; 32]) {
        lock(&self.witnessed).remove(token);
    }

    /// Runs being received now.
    pub fn uploads(&self) -> usize {
        self.uploads.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// What a session wants done after a message.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing to send (a run part taken).
    Quiet,
    /// Send this.
    Reply(VpDown),
    /// Send this, then close the connection.
    Close(VpDown),
    /// Send these, in order.
    Many(Vec<VpDown>),
    /// Close the connection without a word (a goodbye).
    End,
}

struct Upload {
    size: u32,
    hash: [u8; 32],
    sig: Signature,
    body: Vec<u8>,
}

enum State {
    Hello,
    SignIn { nonce: [u8; 32] },
    Ready,
}

/// One connection's rules.
pub struct Session {
    sh: Arc<Shared>,
    export: [u8; 32],
    state: State,
    key: Option<[u8; 32]>,
    upload: Option<Upload>,
    messages: Bucket,
    /// The `Inputs` messages' own bucket.
    inputs: Bucket,
    /// The attempt witnessed on this connection now (#732): its token and the pacer.
    witness: Option<([u8; 32], crate::witness::Pacer)>,
}

impl Drop for Session {
    fn drop(&mut self) {
        if self.upload.take().is_some() {
            self.sh.uploads.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl Session {
    /// A session on a connection whose TLS exporter gave `export` ([`ob_net::verified::export_sign_in`]).
    pub fn new(sh: Arc<Shared>, export: [u8; 32], now_us: u64) -> Self {
        let burst = sh.cfg.message_burst as f64;
        let inputs = Bucket::full(sh.cfg.inputs_burst as f64, now_us);
        Self {
            sh,
            export,
            state: State::Hello,
            key: None,
            upload: None,
            messages: Bucket::full(burst, now_us),
            inputs,
            witness: None,
        }
    }

    /// The key signed in with.
    pub fn key(&self) -> Option<[u8; 32]> {
        self.key
    }

    /// Whether the session is signed in.
    pub fn signed_in(&self) -> bool {
        matches!(self.state, State::Ready)
    }

    fn end_upload(&mut self) -> Option<Upload> {
        let u = self.upload.take();
        if u.is_some() {
            self.sh.uploads.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
        }
        u
    }

    /// Whether `m` reads or writes the store (so it is fed on a blocking thread, never on the network thread).
    fn needs_store(&self, m: &VpUp) -> bool {
        match m {
            VpUp::SignIn { .. }
            | VpUp::SubmitRun { .. }
            | VpUp::StartAttempt { .. }
            | VpUp::RunStatus { .. }
            | VpUp::Board { .. }
            | VpUp::Ghost { .. }
            | VpUp::Witness { .. } => true,
            // The last part of a run stores it.
            VpUp::RunPart(b) => self.upload.as_ref().is_some_and(|u| u.body.len() + b.len() >= u.size as usize),
            _ => false,
        }
    }

    /// Feeds one decoded message.
    pub fn on_message(&mut self, m: VpUp, now_us: u64) -> Step {
        let c = self.sh.cfg;
        // Every message pays: run bytes from the key's byte bucket, everything else from this connection's bucket.
        if let VpUp::RunPart(b) = &m {
            let (Some(key), true) = (self.key, self.upload.is_some()) else {
                return Step::Close(VpDown::Refused(VpRefusal::OutOfOrder));
            };
            let burst = 2.0 * c.max_run as f64;
            let taken =
                lock(&self.sh.bytes).take(key, b.len() as f64, burst, per_hour(c.bytes_per_hour as f64), now_us);
            if let Err(us) = taken {
                self.end_upload();
                return Step::Close(VpDown::Refused(VpRefusal::SlowDown { retry_ms: retry_ms(us) }));
            }
        } else if matches!(m, VpUp::Inputs { .. }) {
            if let Err(us) = self.inputs.take(1.0, c.inputs_burst as f64, per_minute(c.inputs_per_minute), now_us) {
                return Step::Close(VpDown::Refused(VpRefusal::SlowDown { retry_ms: retry_ms(us) }));
            }
        } else if let Err(us) =
            self.messages.take(1.0, c.message_burst as f64, per_minute(c.messages_per_minute), now_us)
        {
            return Step::Close(VpDown::Refused(VpRefusal::SlowDown { retry_ms: retry_ms(us) }));
        }
        match (&self.state, m) {
            (State::Hello, VpUp::Hello { version }) => {
                if version != VERIFIED_VERSION {
                    return Step::Close(VpDown::Refused(VpRefusal::Version { server: VERIFIED_VERSION }));
                }
                let mut nonce = [0u8; 32];
                getrandom::fill(&mut nonce).expect("system randomness");
                self.state = State::SignIn { nonce };
                Step::Reply(VpDown::Challenge { version: VERIFIED_VERSION, nonce, max_run: c.max_run })
            }
            (State::SignIn { nonce }, VpUp::SignIn { key, name, sig }) => {
                if !check_sign_in(&self.export, &self.sh.cert_hash, nonce, &key, &sig) {
                    return Step::Close(VpDown::Refused(VpRefusal::BadSignature));
                }
                // The ban list is read at each sign-in, so a ban takes hold without a restart.
                match self.sh.store().is_banned(&key) {
                    Ok(false) => {}
                    Ok(true) => return Step::Close(VpDown::Refused(VpRefusal::Banned)),
                    Err(e) => {
                        log::error!("verified play: {e}");
                        return Step::Close(VpDown::Refused(VpRefusal::Full));
                    }
                }
                let new = match self.sh.store().sign_in(&key, &name, unix_now()) {
                    Ok(n) => n,
                    Err(StoreError::Full) => return Step::Close(VpDown::Refused(VpRefusal::Full)),
                    Err(e) => {
                        log::error!("verified play: {e}");
                        return Step::Close(VpDown::Refused(VpRefusal::Full));
                    }
                };
                self.key = Some(key);
                self.state = State::Ready;
                Step::Reply(VpDown::SignedIn { new_player: new })
            }
            (State::Ready, VpUp::SubmitRun { size, hash, sig }) => {
                let key = self.key.expect("signed in");
                if self.upload.is_some() {
                    return Step::Close(VpDown::Refused(VpRefusal::OutOfOrder));
                }
                if size > c.max_run {
                    return Step::Reply(VpDown::Refused(VpRefusal::TooLarge { max: c.max_run }));
                }
                if !check_run(&self.sh.cert_hash, &key, &hash, size, &sig) {
                    return Step::Reply(VpDown::Refused(VpRefusal::BadSignature));
                }
                match self.sh.store().may_submit(&key) {
                    Ok(true) => {}
                    Ok(false) => return Step::Reply(VpDown::Refused(VpRefusal::Full)),
                    Err(e) => {
                        log::error!("verified play: {e}");
                        return Step::Reply(VpDown::Refused(VpRefusal::Full));
                    }
                }
                let burst = c.submit_burst as f64;
                if let Err(us) =
                    lock(&self.sh.submits).take(key, 1.0, burst, per_hour(c.submits_per_hour as f64), now_us)
                {
                    return Step::Reply(VpDown::Refused(VpRefusal::SlowDown { retry_ms: retry_ms(us) }));
                }
                // Held bytes stay bounded: at most `max_uploads` runs in memory at once.
                let busy = self.sh.uploads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if busy >= c.max_uploads {
                    self.sh.uploads.fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
                    return Step::Reply(VpDown::Refused(VpRefusal::SlowDown { retry_ms: 5_000 }));
                }
                self.upload = Some(Upload { size, hash, sig, body: Vec::with_capacity((size as usize).min(1 << 20)) });
                Step::Reply(VpDown::SendRun)
            }
            (State::Ready, VpUp::RunPart(b)) => {
                let u = self.upload.as_mut().expect("checked above");
                if u.body.len() + b.len() > u.size as usize {
                    self.end_upload();
                    return Step::Close(VpDown::Refused(VpRefusal::OutOfOrder));
                }
                u.body.extend_from_slice(&b);
                if u.body.len() < u.size as usize {
                    return Step::Quiet;
                }
                let u = self.end_upload().expect("receiving");
                let got: [u8; 32] = Sha256::digest(&u.body).into();
                if got != u.hash {
                    return Step::Reply(VpDown::Refused(VpRefusal::HashMismatch));
                }
                if !looks_like_run(&u.body) {
                    return Step::Reply(VpDown::Refused(VpRefusal::NotARun));
                }
                let key = self.key.expect("signed in");
                if self.sh.trials.is_some() {
                    return Step::Reply(self.attempt_run(key, u));
                }
                match self.sh.store().put_run(&key, &u.hash, &u.sig.to_bytes(), &u.body, unix_now()) {
                    Ok(new) => Step::Reply(VpDown::RunStored { hash: u.hash, new }),
                    Err(StoreError::Full) => Step::Reply(VpDown::Refused(VpRefusal::Full)),
                    Err(e) => {
                        log::error!("verified play: {e}");
                        Step::Reply(VpDown::Refused(VpRefusal::Full))
                    }
                }
            }
            (State::Ready, VpUp::Trials { from }) => {
                let Some(t) = &self.sh.trials else { return Step::Reply(VpDown::Refused(VpRefusal::UnknownTrial)) };
                let day = day_of(self.sh.unix_now());
                let all = t.catalog.list(day, t.config.attempt_ttl);
                let trials: Vec<_> = all.iter().skip(from as usize).take(TRIALS_PAGE).cloned().collect();
                Step::Reply(VpDown::TrialList { from, total: all.len().min(u16::MAX as usize) as u16, day, trials })
            }
            (State::Ready, VpUp::Classes) => match &self.sh.trials {
                Some(t) => Step::Reply(VpDown::ClassList(t.catalog.classes.clone())),
                None => Step::Reply(VpDown::Refused(VpRefusal::UnknownTrial)),
            },
            (State::Ready, VpUp::StartAttempt { trial }) => Step::Reply(self.start_attempt(&trial, now_us)),
            (State::Ready, VpUp::RunStatus { hash }) => Step::Reply(self.run_status(hash)),
            (State::Ready, VpUp::Board { trial, from }) => {
                let Some(t) = &self.sh.trials else { return Step::Reply(VpDown::Refused(VpRefusal::UnknownTrial)) };
                if t.catalog.find(&trial).is_none() {
                    return Step::Reply(VpDown::Refused(VpRefusal::UnknownTrial));
                }
                match self.sh.store().board(&trial, from, BOARD_PAGE) {
                    Ok((total, rows)) => {
                        let rows = rows
                            .into_iter()
                            .map(|e| BoardRow {
                                place: e.place,
                                name: e.name,
                                key: e.player[..8].try_into().unwrap(),
                                ms: e.ms,
                                mark: if e.witnessed { Mark::Witnessed } else { Mark::Verified },
                                run: e.run,
                            })
                            .collect();
                        Step::Reply(VpDown::BoardPage { trial, from, total, rows })
                    }
                    Err(e) => {
                        log::error!("verified play: {e}");
                        Step::Reply(VpDown::Refused(VpRefusal::Full))
                    }
                }
            }
            (State::Ready, VpUp::Ghost { hash }) => {
                if self.sh.trials.is_none() {
                    return Step::Reply(VpDown::Refused(VpRefusal::NoGhost));
                }
                let ghost = match self.sh.store().ghost(&hash) {
                    Ok(Some(g)) => g,
                    Ok(None) => return Step::Reply(VpDown::Refused(VpRefusal::NoGhost)),
                    Err(e) => {
                        log::error!("verified play: {e}");
                        return Step::Reply(VpDown::Refused(VpRefusal::NoGhost));
                    }
                };
                let key = self.key.expect("signed in");
                let hourly = self.sh.trials.as_ref().map_or(0, |t| t.config.ghost_bytes_per_hour) as f64;
                let burst = (hourly / 8.0).max(2.0 * c.max_run as f64);
                if let Err(us) =
                    lock(&self.sh.ghost_bytes).take(key, ghost.len() as f64, burst, per_hour(hourly), now_us)
                {
                    return Step::Reply(VpDown::Refused(VpRefusal::SlowDown { retry_ms: retry_ms(us) }));
                }
                let total = ghost.len() as u32;
                let parts = ghost
                    .chunks(RUN_PART)
                    .enumerate()
                    .map(|(i, d)| VpDown::GhostPart { hash, offset: (i * RUN_PART) as u32, total, data: d.to_vec() })
                    .collect();
                Step::Many(parts)
            }
            (State::Ready, VpUp::Witness { token }) => {
                if self.witness.is_some() {
                    return Step::Close(VpDown::Refused(VpRefusal::OutOfOrder));
                }
                Step::Reply(self.start_witness(token))
            }
            (State::Ready, VpUp::Inputs { lines }) => {
                let Some((_, p)) = self.witness.as_mut() else {
                    return Step::Close(VpDown::Refused(VpRefusal::OutOfOrder));
                };
                // A stream longer than any run this server takes: not a run's inputs.
                if p.bytes() + lines.len() as u64 > u64::from(c.max_run) {
                    self.witness = None;
                    return Step::Close(VpDown::Refused(VpRefusal::TooLarge { max: c.max_run }));
                }
                p.feed(&lines, now_us as f64 / 1e6);
                Step::Quiet
            }
            (State::Ready, VpUp::WitnessEnd) => {
                let Some((token, p)) = self.witness.take() else {
                    return Step::Close(VpDown::Refused(VpRefusal::OutOfOrder));
                };
                let w = p.finish();
                let (kept, why) = match &w.kept {
                    Ok(()) => (true, String::new()),
                    Err(why) => (false, note(why)),
                };
                log::info!(
                    "verified play: attempt {}: {} ticks came live, {}",
                    hex8(&token),
                    w.ticks,
                    if kept { "in time with the clock".to_string() } else { format!("not witnessed: {why}") }
                );
                self.sh.keep_witnessed(token, self.key.expect("signed in"), w, now_us);
                Step::Reply(VpDown::WitnessVerdict { token, kept, note: why })
            }
            (_, VpUp::Bye) => Step::End,
            _ => Step::Close(VpDown::Refused(VpRefusal::OutOfOrder)),
        }
    }

    /// An attempt token for `trial` (open today), within the key's rate and its open attempts.
    fn start_attempt(&mut self, trial: &str, now_us: u64) -> VpDown {
        let Some(t) = &self.sh.trials else { return VpDown::Refused(VpRefusal::UnknownTrial) };
        let now = self.sh.unix_now();
        let Some(spec) = t.catalog.open(trial, day_of(now)) else { return VpDown::Refused(VpRefusal::UnknownTrial) };
        let key = self.key.expect("signed in");
        let c = t.config;
        if let Err(us) = lock(&self.sh.attempts).take(
            key,
            1.0,
            c.attempt_burst as f64,
            per_hour(c.attempts_per_hour as f64),
            now_us,
        ) {
            return VpDown::Refused(VpRefusal::SlowDown { retry_ms: retry_ms(us) });
        }
        let mut token = [0u8; 32];
        getrandom::fill(&mut token).expect("system randomness");
        let expires = c.expires(&spec, now);
        match self.sh.store().add_attempt(&token, &key, &spec.id, now, expires, c.max_open_attempts) {
            Ok(()) => VpDown::Attempt { trial: spec.id, token, expires },
            Err(StoreError::Full) => VpDown::Refused(VpRefusal::Full),
            Err(e) => {
                log::error!("verified play: {e}");
                VpDown::Refused(VpRefusal::Full)
            }
        }
    }

    /// Starts witnessing the attempt of `token`: it must be this key's, unused and in its time.
    fn start_witness(&mut self, token: [u8; 32]) -> VpDown {
        if self.sh.trials.is_none() {
            return VpDown::Refused(VpRefusal::UnknownTrial);
        }
        let key = self.key.expect("signed in");
        match self.sh.store().attempt(&token) {
            Ok(Some(a)) if a.player == key => {
                if a.run.is_some() {
                    return VpDown::Refused(VpRefusal::AttemptUsed);
                }
                if self.sh.unix_now() > a.expires {
                    return VpDown::Refused(VpRefusal::AttemptExpired);
                }
            }
            Ok(_) => return VpDown::Refused(VpRefusal::AttemptUnknown),
            Err(e) => {
                log::error!("verified play: {e}");
                return VpDown::Refused(VpRefusal::Full);
            }
        }
        let rules = self.sh.cfg.witness;
        self.witness = Some((token, crate::witness::Pacer::new(rules)));
        VpDown::Watching { token, slack_ms: rules.slack.as_millis().min(u32::MAX as u128) as u32 }
    }

    /// An attempt's run, its bytes complete and hashed: checked against its token and trial, stored, queued.
    fn attempt_run(&mut self, key: [u8; 32], u: Upload) -> VpDown {
        let t = self.sh.trials.as_ref().expect("trials");
        let head = match read_head(&u.body) {
            Ok(h) => h,
            Err(why) => return VpDown::Refused(VpRefusal::NotTheTrial { why: note(&why) }),
        };
        let Some(token) = head.attempt else { return VpDown::Refused(VpRefusal::NoAttempt) };
        let now = self.sh.unix_now();
        let attempt = match self.sh.store().attempt(&token) {
            Ok(Some(a)) if a.player == key => a,
            Ok(_) => return VpDown::Refused(VpRefusal::AttemptUnknown),
            Err(e) => {
                log::error!("verified play: {e}");
                return VpDown::Refused(VpRefusal::Full);
            }
        };
        // The same run sent again (the game's fallback after a link that failed before the answer came, while the first
        // upload still got in): it is in, so it is answered as stored, not as a used attempt.
        if attempt.run == Some(u.hash) {
            return VpDown::RunStored { hash: u.hash, new: false };
        }
        if attempt.run.is_some() {
            return VpDown::Refused(VpRefusal::AttemptUsed);
        }
        if now > attempt.expires {
            return VpDown::Refused(VpRefusal::AttemptExpired);
        }
        let Some(spec) = t.catalog.find(&attempt.trial) else { return VpDown::Refused(VpRefusal::UnknownTrial) };
        if let Err(why) = check_head(&t.catalog, &spec, &head) {
            return VpDown::Refused(VpRefusal::NotTheTrial { why: note(&why) });
        }
        let text = std::str::from_utf8(&u.body).unwrap_or("");
        let inputs = inputs_hash(text);
        let witnessed = self.sh.is_witnessed(&token, &key, text);
        let stored = self.sh.store().put_attempt_run(&token, &key, &u.hash, &u.sig.to_bytes(), &u.body, &inputs, now);
        let new = match stored {
            Ok(n) => n,
            Err(AttemptError::Unknown) => return VpDown::Refused(VpRefusal::AttemptUnknown),
            // The attempt got a run since it was read: this one, through another connection at the same time (that
            // upload took the mark), is answered as stored.
            Err(AttemptError::Used) => {
                return match self.sh.store().attempt(&token) {
                    Ok(Some(a)) if a.run == Some(u.hash) => VpDown::RunStored { hash: u.hash, new: false },
                    _ => VpDown::Refused(VpRefusal::AttemptUsed),
                };
            }
            Err(AttemptError::Expired) => {
                self.sh.forget_witnessed(&token);
                return VpDown::Refused(VpRefusal::AttemptExpired);
            }
            Err(AttemptError::Store(StoreError::Full)) => return VpDown::Refused(VpRefusal::Full),
            Err(AttemptError::Store(e)) => {
                log::error!("verified play: {e}");
                return VpDown::Refused(VpRefusal::Full);
            }
        };
        if witnessed && let Err(e) = self.sh.store().set_witnessed(&token) {
            log::error!("verified play: {e}");
        }
        // Back-pressure: a full verify queue gives the attempt back; the player submits again later (the stream is kept
        // for that submission).
        if !self.sh.queue_run(u.hash, &attempt.trial, u.body) {
            if let Err(e) = self.sh.store().release_attempt(&token) {
                log::error!("verified play: {e}");
            }
            return VpDown::Refused(VpRefusal::SlowDown { retry_ms: 30_000 });
        }
        self.sh.forget_witnessed(&token);
        VpDown::RunStored { hash: u.hash, new }
    }

    /// How an attempt run fared.
    fn run_status(&self, hash: [u8; 32]) -> VpDown {
        // A store busy with a slow write: "not yet" is an answer, and the player asks again.
        let Some(st) = self.sh.store_within(STATUS_STORE_WAIT) else {
            return VpDown::Status { hash, state: RunState::Queued };
        };
        let state = match st.attempt_of_run(&hash) {
            Ok(None) => RunState::Unknown,
            Ok(Some(_)) => match st.result(&hash) {
                Ok(None) => RunState::Queued,
                Ok(Some(r)) if r.verified => {
                    let mark = if st.witnessed(&hash).unwrap_or(false) { Mark::Witnessed } else { Mark::Verified };
                    RunState::Verified { ms: r.value.unwrap_or(0), mark }
                }
                Ok(Some(r)) => RunState::Refused { note: note(&r.note) },
                Err(e) => {
                    log::error!("verified play: {e}");
                    RunState::Unknown
                }
            },
            Err(e) => {
                log::error!("verified play: {e}");
                RunState::Unknown
            }
        };
        VpDown::Status { hash, state }
    }
}

/// How to start a verified-play server.
pub struct VerifiedServer {
    pub bind: SocketAddr,
    /// `None`: a fresh identity each start (players then get a new key each start: keep one with `--identity`).
    pub identity: Option<ServerIdentity>,
    pub config: VpConfig,
    /// Tests: the seeded lossy link this server sends through.
    pub link: Option<ob_net::LinkProfile>,
    /// The trials it offers (None: it only keeps runs, #730).
    pub trials: Option<Trials>,
    /// Tests: the server's clock (Unix seconds).
    pub clock: Option<Clock>,
}

/// A running verified-play server.
pub struct VerifiedHandle {
    addr: SocketAddr,
    fingerprint: [u8; ob_net::FINGERPRINT_LEN],
    shared: Arc<Shared>,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl VerifiedServer {
    pub fn new(bind: SocketAddr) -> Self {
        Self { bind, identity: None, config: VpConfig::default(), link: None, trials: None, clock: None }
    }

    /// Starts serving with `store` on a thread of its own.
    pub fn start(self, store: RunStore) -> Result<VerifiedHandle, crate::ServerError> {
        let identity = match self.identity {
            Some(i) => i,
            None => ServerIdentity::generate()?,
        };
        let fingerprint = identity.fingerprint();
        let mut shared = Shared::new(self.config, store, identity.cert_hash()).with_trials(self.trials);
        if let Some(c) = self.clock {
            shared = shared.with_clock(c);
        }
        let shared = Arc::new(shared);
        shared.requeue_pending();
        shared.prune();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(MAX_STORE_JOBS + 2)
            .build()?;
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        let (bind, link, sh, quic_idle) = (self.bind, self.link, shared.clone(), self.config.quic_idle);
        let thread = std::thread::Builder::new().name("ob-verified".into()).spawn(move || {
            rt.block_on(async move {
                match ob_net::listen_verified_idle(bind, &identity, link, quic_idle) {
                    Ok(ep) => {
                        let _ = ready_tx.send(ep.local_addr().map_err(NetError::from));
                        serve(Some(ep), None, sh, stop_rx).await;
                    }
                    Err(e) => {
                        let _ = ready_tx.send(Err(e));
                    }
                }
            })
        })?;
        let addr = ready_rx.recv().map_err(|_| std::io::Error::other("server thread ended"))??;
        Ok(VerifiedHandle { addr, fingerprint, shared, stop: Some(stop_tx), thread: Some(thread) })
    }

    /// Starts verified play beside a lobby or world server (#991): no socket of its own. The lobby server's endpoint
    /// answers the verified-play ALPN too ([`ob_net::answer_verified_too`]) and hands each such connection through the
    /// returned [`VerifiedDoor`] (`crate::Server::verified`). `self.identity` must be set and be the lobby server's,
    /// so the players' keys are bound to the certificate they see; `bind` is ignored. The sessions, limits, store,
    /// sweep and retention are the stand-alone server's, on a thread of their own.
    pub fn start_beside(self, store: RunStore) -> Result<(VerifiedHandle, VerifiedDoor), crate::ServerError> {
        let identity = self.identity.ok_or_else(|| std::io::Error::other("verified play beside a server needs its identity"))?;
        let fingerprint = identity.fingerprint();
        let mut shared = Shared::new(self.config, store, identity.cert_hash()).with_trials(self.trials);
        if let Some(c) = self.clock {
            shared = shared.with_clock(c);
        }
        let shared = Arc::new(shared);
        shared.requeue_pending();
        shared.prune();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .max_blocking_threads(MAX_STORE_JOBS + 2)
            .build()?;
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel();
        let (door_tx, door_rx) = tokio::sync::mpsc::channel(HANDED_QUEUE);
        let sh = shared.clone();
        let thread = std::thread::Builder::new()
            .name("ob-verified".into())
            .spawn(move || rt.block_on(serve(None, Some(door_rx), sh, stop_rx)))?;
        let door = VerifiedDoor { sh: shared.clone(), tx: door_tx };
        Ok((VerifiedHandle { addr: self.bind, fingerprint, shared, stop: Some(stop_tx), thread: Some(thread) }, door))
    }
}

/// Connections handed over and not yet picked up by the verified-play thread; more are closed at once.
const HANDED_QUEUE: usize = 64;

/// Where a lobby or world server hands its verified-play connections (#991, [`VerifiedServer::start_beside`]).
#[derive(Clone)]
pub struct VerifiedDoor {
    sh: Arc<Shared>,
    tx: tokio::sync::mpsc::Sender<(quinn::Connection, IpAddr)>,
}

impl VerifiedDoor {
    /// Whether a connection from `ip` may start a session: verified play's own limits (its rate per address, its open
    /// connections per address and in all), exactly as its own socket applies them. Counts it open when so; a
    /// connection admitted here must be given to [`Self::hand`].
    pub fn admit(&self, ip: IpAddr) -> bool {
        self.sh.admit(ip, self.sh.now_us())
    }

    /// The SHA-256 of the certificate the service binds the players' keys to (the lobby server's must be the same).
    pub fn cert_hash(&self) -> [u8; 32] {
        self.sh.cert_hash
    }

    /// Hands an admitted connection (its handshake done, on the verified-play ALPN) over to a session. When the
    /// verified-play thread is behind or gone, the connection is closed and its place given back.
    pub fn hand(&self, conn: quinn::Connection, ip: IpAddr) {
        if let Err(e) = self.tx.try_send((conn, ip)) {
            let (conn, ip) = e.into_inner();
            conn.close(1u32.into(), b"busy");
            self.sh.release(ip);
        }
    }
}

impl VerifiedHandle {
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// The server certificate's fingerprint (players may pin it).
    pub fn fingerprint(&self) -> [u8; ob_net::FINGERPRINT_LEN] {
        self.fingerprint
    }

    /// The shared state (the store and the limits).
    pub fn shared(&self) -> &Arc<Shared> {
        &self.shared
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

impl Drop for VerifiedHandle {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

/// One place of [`MAX_STORE_JOBS`], given back when dropped (also when the job panics).
struct StoreJob(Arc<Shared>);

impl StoreJob {
    fn take(sh: &Arc<Shared>) -> Option<Self> {
        use std::sync::atomic::Ordering::SeqCst;
        let job = Self(sh.clone());
        // Over the limit, dropping `job` takes the count back.
        (sh.store_jobs.fetch_add(1, SeqCst) < MAX_STORE_JOBS).then_some(job)
    }
}

impl Drop for StoreJob {
    fn drop(&mut self) {
        self.0.store_jobs.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The requeue sweep or the retention, marked as running until dropped (also when it panics).
struct Upkeep {
    sh: Arc<Shared>,
    retention: bool,
}

impl Upkeep {
    fn flag(sh: &Shared, retention: bool) -> &std::sync::atomic::AtomicBool {
        if retention { &sh.pruning } else { &sh.sweeping }
    }

    fn begin(sh: &Arc<Shared>, retention: bool) -> Option<Self> {
        let running = Self::flag(sh, retention).swap(true, std::sync::atomic::Ordering::SeqCst);
        (!running).then(|| Self { sh: sh.clone(), retention })
    }
}

impl Drop for Upkeep {
    fn drop(&mut self) {
        Self::flag(&self.sh, self.retention).store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The sweep or the retention on a blocking thread (they read and write the store). Each runs at most once at a time;
/// one never makes the other skip its turn (both are due together every hour).
fn maintain(sh: &Arc<Shared>, retention: bool) {
    let Some(job) = Upkeep::begin(sh, retention) else { return };
    tokio::task::spawn_blocking(move || {
        if job.retention {
            job.sh.prune();
        } else {
            job.sh.requeue_pending();
        }
    });
}

/// The sessions: from the server's own endpoint, or (`handed`) from a lobby server's socket (#991), never both.
async fn serve(
    ep: Option<quinn::Endpoint>,
    mut handed: Option<tokio::sync::mpsc::Receiver<(quinn::Connection, IpAddr)>>,
    sh: Arc<Shared>,
    mut stop: tokio::sync::oneshot::Receiver<()>,
) {
    let mut sweep = tokio::time::interval(Duration::from_secs(30));
    sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut retention = tokio::time::interval(Duration::from_secs(3600));
    retention.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    retention.reset();
    loop {
        tokio::select! {
            _ = &mut stop => break,
            _ = sweep.tick() => maintain(&sh, false),
            _ = retention.tick() => maintain(&sh, true),
            handed_conn = async {
                match handed.as_mut() {
                    Some(rx) => rx.recv().await,
                    None => std::future::pending().await,
                }
            } => {
                // Admitted by the door already (its limits are counted); the handshake is done.
                let Some((conn, ip)) = handed_conn else {
                    handed = None;
                    continue;
                };
                let sh2 = sh.clone();
                tokio::spawn(async move {
                    session(conn, &sh2).await;
                    sh2.release(ip);
                });
            }
            incoming = async {
                match ep.as_ref() {
                    Some(ep) => ep.accept().await,
                    None => std::future::pending().await,
                }
            } => {
                let Some(incoming) = incoming else { break };
                // Limits by address count only an address QUIC proved (a retry), so a spoofed one cannot use them up.
                if !incoming.remote_address_validated() {
                    let _ = incoming.retry();
                    continue;
                }
                let ip = incoming.remote_address().ip();
                if !sh.admit(ip, sh.now_us()) {
                    incoming.refuse();
                    continue;
                }
                let sh2 = sh.clone();
                tokio::spawn(async move {
                    connection(incoming, &sh2).await;
                    sh2.release(ip);
                });
            }
        }
    }
    if let Some(ep) = ep {
        ep.close(0u32.into(), b"server closing");
        let _ = tokio::time::timeout(Duration::from_millis(500), ep.wait_idle()).await;
    }
}

async fn connection(incoming: quinn::Incoming, sh: &Arc<Shared>) {
    let Ok(connecting) = incoming.accept() else { return };
    let Ok(Ok(conn)) = tokio::time::timeout(sh.cfg.sign_in_timeout, connecting).await else { return };
    session(conn, sh).await;
}

/// One verified-play session on a connection whose handshake is done.
async fn session(conn: quinn::Connection, sh: &Arc<Shared>) {
    let c = sh.cfg;
    let Ok(export) = export_sign_in(&conn) else { return };
    let Ok(Ok((mut send, mut recv))) = tokio::time::timeout(c.sign_in_timeout, conn.accept_bi()).await else {
        conn.close(1u32.into(), b"no stream");
        return;
    };
    let mut session = Some(Session::new(sh.clone(), export, sh.now_us()));
    let mut reader = FrameReader::new();
    loop {
        let Some(mut s) = session.take() else { break };
        let wait = if s.signed_in() { c.idle_timeout } else { c.sign_in_timeout };
        let msg = match read_frame(&mut recv, &mut reader, wait).await {
            Ok(Some(p)) => decode_control::<VpUp>(&p),
            Ok(None) => break,
            Err(_) => {
                conn.close(1u32.into(), b"protocol");
                break;
            }
        };
        let step = match msg {
            Ok(m) if s.needs_store(&m) => {
                // The store is SQLite on a disk: a commit may take seconds. It never runs on this thread, which keeps
                // every connection alive and every handshake going; the player waits for the answer.
                if let Some(job) = StoreJob::take(sh) {
                    let now = sh.now_us();
                    let done = tokio::task::spawn_blocking(move || {
                        let _job = job;
                        let step = s.on_message(m, now);
                        (s, step)
                    })
                    .await;
                    match done {
                        Ok((s, step)) => {
                            session = Some(s);
                            step
                        }
                        Err(_) => break,
                    }
                } else {
                    session = Some(s);
                    Step::Reply(VpDown::Refused(VpRefusal::SlowDown { retry_ms: 5_000 }))
                }
            }
            Ok(m) => {
                let step = s.on_message(m, sh.now_us());
                session = Some(s);
                step
            }
            Err(_) => {
                session = Some(s);
                Step::Close(VpDown::Refused(VpRefusal::OutOfOrder))
            }
        };
        let (reply, close) = match step {
            Step::Quiet => continue,
            Step::Many(rs) => {
                for r in &rs {
                    let Ok(f) = encode_control(r) else { break };
                    if send.write_all(&f).await.is_err() {
                        break;
                    }
                }
                continue;
            }
            Step::Reply(r) => (Some(r), false),
            Step::Close(r) => (Some(r), true),
            Step::End => (None, true),
        };
        if let Some(r) = &reply {
            let Ok(f) = encode_control(r) else { break };
            debug_assert!(f.len() <= MAX_CONTROL + 2);
            if send.write_all(&f).await.is_err() {
                break;
            }
        }
        if close {
            if let Some(VpDown::Refused(r)) = &reply {
                log::info!("verified play: {} refused: {r:?}", conn.remote_address());
            }
            let _ = send.finish();
            // Closing drops what the peer has not yet acknowledged, and a lost packet is only sent again after a
            // round trip or two: on a lossy or slow line (or a loaded PC) the reason for the refusal must get
            // through first. Bounded, so a peer that never answers holds the connection only this long.
            tokio::select! {
                _ = tokio::time::timeout(CLOSE_GRACE, send.stopped()) => {}
                _ = conn.closed() => {}
            }
            conn.close(0u32.into(), b"");
            return;
        }
    }
    conn.close(0u32.into(), b"");
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_net::player_key::PlayerKey;

    const CERT: [u8; 32] = [9; 32];
    const EXPORT: [u8; 32] = [4; 32];

    fn shared(cfg: VpConfig) -> Arc<Shared> {
        Arc::new(Shared::new(cfg, RunStore::in_memory(cfg.store).unwrap(), CERT))
    }

    fn run_file(n: u32, pad: usize) -> Vec<u8> {
        format!("OBSIM 1 schema=ob.run/1.2\nT {n}\n{}END\n", "x".repeat(pad)).into_bytes()
    }

    /// A session through the sign-in.
    fn signed_in(sh: &Arc<Shared>, key: &PlayerKey, export: [u8; 32]) -> Session {
        let mut s = Session::new(sh.clone(), export, 0);
        let Step::Reply(VpDown::Challenge { nonce, .. }) = s.on_message(VpUp::Hello { version: VERIFIED_VERSION }, 0)
        else {
            panic!("no challenge")
        };
        let p = key.public();
        let sig = Signature::from_bytes(&key.sign(&sign_in_message(&export, &CERT, &nonce, &p)));
        let new_player = sh.store().name(&p).unwrap().is_none();
        assert_eq!(
            s.on_message(VpUp::SignIn { key: p, name: "Ann".into(), sig }, 0),
            Step::Reply(VpDown::SignedIn { new_player })
        );
        s
    }

    fn submit(s: &mut Session, key: &PlayerKey, run: &[u8], now: u64) -> Vec<Step> {
        let hash: [u8; 32] = Sha256::digest(run).into();
        let sig = Signature::from_bytes(&key.sign(&run_message(&CERT, &hash, run.len() as u32)));
        let mut out = vec![s.on_message(VpUp::SubmitRun { size: run.len() as u32, hash, sig }, now)];
        if out[0] == Step::Reply(VpDown::SendRun) {
            for p in run.chunks(RUN_PART) {
                let st = s.on_message(VpUp::RunPart(p.to_vec()), now);
                if st != Step::Quiet {
                    out.push(st);
                }
            }
        }
        out
    }

    /// A job that panics gives its place back (else 64 of them would end all store work for good), and the limit holds.
    #[test]
    fn a_panicking_job_gives_its_place_back() {
        let sh = shared(VpConfig::default());
        let all: Vec<_> = (0..MAX_STORE_JOBS).map(|_| StoreJob::take(&sh).expect("a free place")).collect();
        assert!(StoreJob::take(&sh).is_none() && StoreJob::take(&sh).is_none(), "the limit");
        drop(all);
        for _ in 0..MAX_STORE_JOBS + 1 {
            let job = StoreJob::take(&sh).expect("the place came back");
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _job = job;
                panic!("a job's panic (on purpose)");
            }));
        }
        assert_eq!(sh.store_jobs.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    /// The sweep and the retention are due together every hour: neither keeps the other from its turn, and a panic in
    /// one does not end it for good.
    #[test]
    fn the_sweep_and_the_retention_do_not_skip_each_other() {
        let sh = shared(VpConfig::default());
        let sweep = Upkeep::begin(&sh, false).expect("the sweep starts");
        assert!(Upkeep::begin(&sh, false).is_none(), "one sweep at a time");
        let retention = Upkeep::begin(&sh, true).expect("the retention starts beside it");
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _job = sweep;
            panic!("a sweep's panic (on purpose)");
        }));
        assert!(Upkeep::begin(&sh, false).is_some(), "the next sweep starts");
        assert!(Upkeep::begin(&sh, true).is_none(), "the retention still runs");
        drop(retention);
        assert!(Upkeep::begin(&sh, true).is_some());
    }

    #[test]
    fn a_session_signs_in_and_stores_a_run_once() {
        let sh = shared(VpConfig::default());
        let k = PlayerKey::generate().unwrap();
        let mut s = signed_in(&sh, &k, EXPORT);
        let run = run_file(1, 10_000);
        let h: [u8; 32] = Sha256::digest(&run).into();
        assert_eq!(submit(&mut s, &k, &run, 1)[1], Step::Reply(VpDown::RunStored { hash: h, new: true }));
        assert_eq!(submit(&mut s, &k, &run, 2)[1], Step::Reply(VpDown::RunStored { hash: h, new: false }));
        assert_eq!(sh.store().runs().unwrap(), 1);
        assert_eq!(sh.uploads(), 0);
    }

    #[test]
    fn a_banned_key_is_refused_at_the_sign_in_and_a_lifted_ban_lets_it_in() {
        let sh = shared(VpConfig::default());
        let k = PlayerKey::generate().unwrap();
        let sign_in = |sh: &Arc<Shared>| {
            let mut s = Session::new(sh.clone(), EXPORT, 0);
            let Step::Reply(VpDown::Challenge { nonce, .. }) = s.on_message(VpUp::Hello { version: VERIFIED_VERSION }, 0)
            else {
                panic!("no challenge")
            };
            let p = k.public();
            let sig = Signature::from_bytes(&k.sign(&sign_in_message(&EXPORT, &CERT, &nonce, &p)));
            s.on_message(VpUp::SignIn { key: p, name: "Ann".into(), sig }, 0)
        };
        assert_eq!(sign_in(&sh), Step::Reply(VpDown::SignedIn { new_player: true }));
        sh.store().ban(&k.public(), "test", 5).unwrap();
        assert_eq!(sign_in(&sh), Step::Close(VpDown::Refused(VpRefusal::Banned)));
        sh.store().unban(&k.public()).unwrap();
        assert_eq!(sign_in(&sh), Step::Reply(VpDown::SignedIn { new_player: false }));
    }

    #[test]
    fn the_retention_timer_deletes_what_is_older_than_retain_days_and_zero_keeps_everything() {
        let day = 86_400;
        let now = 1_800_000_000i64;
        let at = |n: i64| -> Clock { Arc::new(move || n) };
        let k = PlayerKey::generate().unwrap();
        let fill = |sh: &Arc<Shared>| {
            sh.store().sign_in(&k.public(), "Ann", now - 400 * day).unwrap();
            sh.store().put_run(&k.public(), &Sha256::digest(run_file(1, 10)).into(), &[0; 64], &run_file(1, 10), now - 400 * day).unwrap();
        };
        let cfg = VpConfig { retain_days: 365, ..VpConfig::default() };
        let sh = Arc::new(Shared::new(cfg, RunStore::in_memory(cfg.store).unwrap(), CERT).with_clock(at(now)));
        fill(&sh);
        let d = sh.prune();
        assert_eq!((d.players, d.runs), (1, 1));
        let players = sh.store().players().unwrap();
        let runs = sh.store().runs().unwrap();
        assert_eq!((players, runs), (0, 0));
        let cfg = VpConfig { retain_days: 0, ..VpConfig::default() };
        let sh = Arc::new(Shared::new(cfg, RunStore::in_memory(cfg.store).unwrap(), CERT).with_clock(at(now)));
        fill(&sh);
        assert_eq!(sh.prune(), Default::default());
        let players = sh.store().players().unwrap();
        let runs = sh.store().runs().unwrap();
        assert_eq!((players, runs), (1, 1));
    }

    #[test]
    fn a_forged_or_misbound_sign_in_is_refused() {
        let sh = shared(VpConfig::default());
        let k = PlayerKey::generate().unwrap();
        let other = PlayerKey::generate().unwrap();
        let try_sig = |make: &dyn Fn(&[u8; 32]) -> ([u8; 32], Signature)| {
            let mut s = Session::new(sh.clone(), EXPORT, 0);
            let Step::Reply(VpDown::Challenge { nonce, .. }) = s.on_message(VpUp::Hello { version: VERIFIED_VERSION }, 0) else {
                panic!()
            };
            let (key, sig) = make(&nonce);
            s.on_message(VpUp::SignIn { key, name: "Eve".into(), sig }, 0)
        };
        let refused = Step::Close(VpDown::Refused(VpRefusal::BadSignature));
        // Another key's signature under this key.
        assert_eq!(
            try_sig(&|n| (
                k.public(),
                Signature::from_bytes(&other.sign(&sign_in_message(&EXPORT, &CERT, n, &k.public())))
            )),
            refused
        );
        // Another server's certificate, another session's export, a stale nonce, zeros.
        assert_eq!(
            try_sig(&|n| (
                k.public(),
                Signature::from_bytes(&k.sign(&sign_in_message(&EXPORT, &[1; 32], n, &k.public())))
            )),
            refused
        );
        assert_eq!(
            try_sig(&|n| (
                k.public(),
                Signature::from_bytes(&k.sign(&sign_in_message(&[5; 32], &CERT, n, &k.public())))
            )),
            refused
        );
        assert_eq!(
            try_sig(&|_| (
                k.public(),
                Signature::from_bytes(&k.sign(&sign_in_message(&EXPORT, &CERT, &[0; 32], &k.public())))
            )),
            refused
        );
        assert_eq!(try_sig(&|_| (k.public(), Signature([0; 32], [0; 32]))), refused);
        assert_eq!(sh.store().players().unwrap(), 0);
    }

    #[test]
    fn out_of_order_messages_and_other_versions_close_the_session() {
        let sh = shared(VpConfig::default());
        let k = PlayerKey::generate().unwrap();
        let mut s = Session::new(sh.clone(), EXPORT, 0);
        assert_eq!(s.on_message(VpUp::RunPart(vec![1]), 0), Step::Close(VpDown::Refused(VpRefusal::OutOfOrder)));
        let mut s = Session::new(sh.clone(), EXPORT, 0);
        assert_eq!(
            s.on_message(VpUp::Hello { version: 99 }, 0),
            Step::Close(VpDown::Refused(VpRefusal::Version { server: VERIFIED_VERSION }))
        );
        let mut s = Session::new(sh.clone(), EXPORT, 0);
        let sig = Signature([0; 32], [0; 32]);
        assert_eq!(
            s.on_message(VpUp::SubmitRun { size: 10, hash: [0; 32], sig }, 0),
            Step::Close(VpDown::Refused(VpRefusal::OutOfOrder))
        );
        // More bytes than announced.
        let mut s = signed_in(&sh, &k, EXPORT);
        let run = run_file(2, 0);
        let hash: [u8; 32] = Sha256::digest(&run).into();
        let sig = Signature::from_bytes(&k.sign(&run_message(&CERT, &hash, 5)));
        assert_eq!(s.on_message(VpUp::SubmitRun { size: 5, hash, sig }, 0), Step::Reply(VpDown::SendRun));
        assert_eq!(s.on_message(VpUp::RunPart(run), 0), Step::Close(VpDown::Refused(VpRefusal::OutOfOrder)));
        assert_eq!(sh.uploads(), 0);
    }

    #[test]
    fn size_cap_hash_check_run_check_and_a_signature_for_other_bytes() {
        let cfg = VpConfig { max_run: 8_000, ..VpConfig::default() };
        let sh = shared(cfg);
        let k = PlayerKey::generate().unwrap();
        let mut s = signed_in(&sh, &k, EXPORT);
        assert_eq!(
            submit(&mut s, &k, &run_file(1, 9_000), 0),
            vec![Step::Reply(VpDown::Refused(VpRefusal::TooLarge { max: 8_000 }))]
        );
        assert_eq!(
            submit(&mut s, &k, b"not a run file at all", 0)[1],
            Step::Reply(VpDown::Refused(VpRefusal::NotARun))
        );
        // Announced with one hash, other bytes sent.
        let run = run_file(3, 100);
        let hash: [u8; 32] = Sha256::digest(&run).into();
        let sig = Signature::from_bytes(&k.sign(&run_message(&CERT, &hash, run.len() as u32)));
        assert_eq!(
            s.on_message(VpUp::SubmitRun { size: run.len() as u32, hash, sig }, 0),
            Step::Reply(VpDown::SendRun)
        );
        let mut other = run.clone();
        other[20] ^= 1;
        assert_eq!(s.on_message(VpUp::RunPart(other), 0), Step::Reply(VpDown::Refused(VpRefusal::HashMismatch)));
        // A submission signed by another key.
        let eve = PlayerKey::generate().unwrap();
        let sig = Signature::from_bytes(&eve.sign(&run_message(&CERT, &hash, run.len() as u32)));
        assert_eq!(
            s.on_message(VpUp::SubmitRun { size: run.len() as u32, hash, sig }, 0),
            Step::Reply(VpDown::Refused(VpRefusal::BadSignature))
        );
        assert_eq!(sh.store().runs().unwrap(), 0);
    }

    #[test]
    fn rate_limits_on_messages_submissions_bytes_and_connections() {
        let cfg = VpConfig {
            message_burst: 5,
            messages_per_minute: 60,
            submit_burst: 2,
            submits_per_hour: 3600,
            connect_burst: 3,
            connects_per_minute: 60,
            max_per_address: 2,
            ..VpConfig::default()
        };
        let sh = shared(cfg);
        let k = PlayerKey::generate().unwrap();
        // Messages: hello and sign-in took 2 of 5; three more pass, the next closes.
        let mut s = signed_in(&sh, &k, EXPORT);
        let sig = Signature([0; 32], [0; 32]);
        let bad = || VpUp::SubmitRun { size: 1, hash: [0; 32], sig };
        for _ in 0..3 {
            assert_eq!(s.on_message(bad(), 0), Step::Reply(VpDown::Refused(VpRefusal::BadSignature)));
        }
        assert!(matches!(s.on_message(bad(), 0), Step::Close(VpDown::Refused(VpRefusal::SlowDown { .. }))));
        // A second later one token is back.
        assert_eq!(s.on_message(bad(), 1_000_000), Step::Reply(VpDown::Refused(VpRefusal::BadSignature)));
        // Submissions per key, across connections: two, then slow down, then one a second.
        let mut s = signed_in(&sh, &k, [6; 32]);
        assert!(matches!(submit(&mut s, &k, &run_file(1, 0), 0)[1], Step::Reply(VpDown::RunStored { .. })));
        let mut s2 = signed_in(&sh, &k, [7; 32]);
        assert!(matches!(submit(&mut s2, &k, &run_file(2, 0), 0)[1], Step::Reply(VpDown::RunStored { .. })));
        assert!(matches!(
            submit(&mut s2, &k, &run_file(3, 0), 0)[..],
            [Step::Reply(VpDown::Refused(VpRefusal::SlowDown { .. }))]
        ));
        assert!(matches!(submit(&mut s2, &k, &run_file(3, 0), 1_000_000)[1], Step::Reply(VpDown::RunStored { .. })));
        // Connections: two open at once from one address; after closing, the rate (3 at once) still holds.
        let ip: IpAddr = "192.0.2.1".parse().unwrap();
        assert!(sh.admit(ip, 0));
        assert!(sh.admit(ip, 0));
        assert!(!sh.admit(ip, 0), "two open at once");
        sh.release(ip);
        assert!(sh.admit(ip, 0));
        sh.release(ip);
        assert!(!sh.admit(ip, 0), "three in the burst");
        assert!(sh.admit("192.0.2.2".parse().unwrap(), 0), "another address is not affected");
    }

    #[test]
    fn run_bytes_per_key_are_rate_limited_and_uploads_at_once_are_capped() {
        let cfg = VpConfig { max_run: 10_000, bytes_per_hour: 3_600_000, max_uploads: 1, ..VpConfig::default() };
        let sh = shared(cfg);
        let k = PlayerKey::generate().unwrap();
        let mut s = signed_in(&sh, &k, EXPORT);
        // The byte burst is two of the largest runs (20 000 bytes), refilled at 1000 a second.
        assert!(matches!(submit(&mut s, &k, &run_file(1, 9_900), 0)[1], Step::Reply(VpDown::RunStored { .. })));
        assert!(matches!(submit(&mut s, &k, &run_file(2, 9_900), 0)[1], Step::Reply(VpDown::RunStored { .. })));
        let st = submit(&mut s, &k, &run_file(3, 9_900), 0);
        assert!(matches!(st.get(1), Some(Step::Close(VpDown::Refused(VpRefusal::SlowDown { .. })))), "{st:?}");
        assert_eq!(sh.uploads(), 0);
        // One upload at once: a second connection waits.
        let k2 = PlayerKey::generate().unwrap();
        let mut a = signed_in(&sh, &k2, [1; 32]);
        let mut b = signed_in(&sh, &k2, [2; 32]);
        let run = run_file(4, 10);
        let hash: [u8; 32] = Sha256::digest(&run).into();
        let sig = Signature::from_bytes(&k2.sign(&run_message(&CERT, &hash, run.len() as u32)));
        let m = || VpUp::SubmitRun { size: run.len() as u32, hash, sig };
        assert_eq!(a.on_message(m(), 0), Step::Reply(VpDown::SendRun));
        assert!(matches!(b.on_message(m(), 0), Step::Reply(VpDown::Refused(VpRefusal::SlowDown { .. }))));
        drop(a);
        assert_eq!(sh.uploads(), 0, "a dropped connection gives its upload back");
        assert_eq!(b.on_message(m(), 0), Step::Reply(VpDown::SendRun));
    }

    // ---- trials (#733), with a stand-in verifier ----------------------------------------------------------------

    type Job = (Vec<u8>, String, Box<dyn FnOnce(ob_verify::Report) + Send>);

    /// Holds the queued runs until [`Stub::run_all`]; a run's report follows its text: `X differs` differs at tick 7,
    /// `T <ms>` is the finish time of an identical run (none: identical, not finished).
    #[derive(Default)]
    struct Stub {
        busy: std::sync::atomic::AtomicBool,
        held: Mutex<Vec<Job>>,
    }

    impl Verifier for Stub {
        fn queue(&self, run: Vec<u8>, settings: String, done: Box<dyn FnOnce(ob_verify::Report) + Send>) -> bool {
            if self.busy.load(std::sync::atomic::Ordering::SeqCst) {
                return false;
            }
            lock(&self.held).push((run, settings, done));
            true
        }
    }

    impl Stub {
        fn run_all(&self) -> Vec<String> {
            let jobs: Vec<Job> = std::mem::take(&mut *lock(&self.held));
            let mut settings = Vec::new();
            for (run, set, done) in jobs {
                settings.push(set);
                let text = String::from_utf8(run).unwrap();
                let report = if text.contains("\nX differs\n") {
                    ob_verify::Report {
                        verdict: ob_verify::Verdict::Differs { tick: 7, what: "car 0's position".into() },
                        ticks: 7,
                        outcome: None,
                        root: None,
                    }
                } else {
                    let ms = text.lines().find_map(|l| l.strip_prefix("T ")).and_then(|v| v.parse::<u32>().ok());
                    ob_verify::Report {
                        verdict: ob_verify::Verdict::Identical,
                        ticks: 100,
                        outcome: Some(ob_verify::Outcome {
                            finished: ms.is_some(),
                            time: ms.map(|m| m as f32 / 1000.0),
                            place: 1,
                            best: None,
                            laps: vec![],
                        }),
                        root: Some(42),
                    }
                };
                done(report);
            }
            settings
        }
    }

    const DAY: u32 = 20_803;

    fn trial_server(clock: Arc<std::sync::atomic::AtomicI64>) -> (Arc<Shared>, Arc<Stub>) {
        let stub = Arc::new(Stub::default());
        let cfg = VpConfig::default();
        let trials = Trials {
            catalog: crate::trials::sample_catalog(),
            config: crate::trials::TrialsConfig { copy_compare: 10, ..Default::default() },
            verifier: stub.clone(),
        };
        let sh = Shared::new(cfg, RunStore::in_memory(cfg.store).unwrap(), CERT)
            .with_trials(Some(trials))
            .with_clock(Arc::new(move || clock.load(std::sync::atomic::Ordering::SeqCst)));
        (Arc::new(sh), stub)
    }

    fn clock_at(day: u32, secs: i64) -> Arc<std::sync::atomic::AtomicI64> {
        Arc::new(std::sync::atomic::AtomicI64::new(i64::from(day) * crate::trials::DAY_S + secs))
    }

    fn attempt(s: &mut Session, trial: &str) -> [u8; 32] {
        match s.on_message(VpUp::StartAttempt { trial: trial.into() }, 0) {
            Step::Reply(VpDown::Attempt { trial: t, token, .. }) if t == trial => token,
            other => panic!("no attempt: {other:?}"),
        }
    }

    /// A time trial's run of 4701 forward in a car of class 3, with `inputs` as its input lines.
    fn trial_run(token: Option<&[u8; 32]>, extra: &str, inputs: &[&str], ms: Option<u32>) -> Vec<u8> {
        let mut t = format!(
            "OBSIM 1 schema=ob.run/1.2 mode=race seed=5 race=tt-4701-f track=4701 laps=1 car=240SX math=1 build=0.12.0 inputs=1{extra}{}\n",
            token.map(|t| format!(" {}", attempt_word(t))).unwrap_or_default()
        );
        for i in inputs {
            t.push_str(i);
            t.push('\n');
        }
        if let Some(ms) = ms {
            t.push_str(&format!("T {ms}\n"));
        }
        t.push_str("END finish\n");
        t.into_bytes()
    }

    fn inputs(seed: u32, n: u32) -> Vec<String> {
        (0..n).map(|i| format!("I {i} 0.016666668 1 0 0 {}", (i * seed) % 7)).collect()
    }

    fn refs(v: &[String]) -> Vec<&str> {
        v.iter().map(String::as_str).collect()
    }

    fn stored(st: &[Step]) -> [u8; 32] {
        match st.last() {
            Some(Step::Reply(VpDown::RunStored { hash, .. })) => *hash,
            other => panic!("not stored: {other:?}"),
        }
    }

    fn refusal(st: &[Step]) -> VpRefusal {
        match st.last() {
            Some(Step::Reply(VpDown::Refused(r))) => r.clone(),
            other => panic!("not refused: {other:?}"),
        }
    }

    fn status(s: &mut Session, hash: [u8; 32]) -> RunState {
        match s.on_message(VpUp::RunStatus { hash }, 0) {
            Step::Reply(VpDown::Status { state, .. }) => state,
            other => panic!("{other:?}"),
        }
    }

    fn board(s: &mut Session, trial: &str) -> Vec<BoardRow> {
        match s.on_message(VpUp::Board { trial: trial.into(), from: 0 }, 0) {
            Step::Reply(VpDown::BoardPage { rows, total, .. }) => {
                assert_eq!(total as usize, rows.len());
                rows
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_trial_lists_hands_out_attempts_verifies_and_fills_its_board() {
        let (sh, stub) = trial_server(clock_at(DAY, 3600));
        let (ann, bob, cy) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
        let mut a = signed_in(&sh, &ann, [1; 32]);
        let Step::Reply(VpDown::TrialList { total, day, trials, .. }) = a.on_message(VpUp::Trials { from: 0 }, 0) else {
            panic!()
        };
        assert_eq!((total, day, trials.len()), (15, DAY, 15));
        assert!(trials[0].daily && trials[0].id == "daily-20261216");
        let Step::Reply(VpDown::ClassList(classes)) = a.on_message(VpUp::Classes, 0) else { panic!() };
        assert_eq!(classes.len(), 2);
        let trial = "tt-4701-f.c3";
        let mut runs = Vec::new();
        for (k, ms, seed) in [(&ann, 61_500, 1), (&bob, 59_250, 2), (&cy, 61_500, 3)] {
            let mut s = signed_in(&sh, k, [ms as u8 ^ seed as u8; 32]);
            let tok = attempt(&mut s, trial);
            let h = stored(&submit(&mut s, k, &trial_run(Some(&tok), "", &refs(&inputs(seed, 50)), Some(ms)), 0));
            assert_eq!(status(&mut s, h), RunState::Queued);
            runs.push((s, h));
        }
        // Ann's second, slower run does not replace her best.
        let tok = attempt(&mut a, trial);
        let slow = stored(&submit(&mut a, &ann, &trial_run(Some(&tok), "", &refs(&inputs(5, 50)), Some(70_000)), 0));
        assert_eq!(stub.run_all(), vec![String::new(); 4], "the trial's settings (all native) go to the worker");
        assert_eq!(status(&mut a, slow), RunState::Verified { ms: 70_000, mark: Mark::Verified });
        let rows = board(&mut a, trial);
        let got: Vec<(u32, u64, [u8; 32])> = rows.iter().map(|r| (r.place, r.ms, r.run)).collect();
        assert_eq!(
            got,
            vec![(1, 59_250, runs[1].1), (2, 61_500, runs[0].1), (2, 61_500, runs[2].1)],
            "best per key, equal times share a place, the earlier first"
        );
        assert_eq!(rows[0].key, bob.public()[..8]);
        // The ghost of a board run: its positions, no inputs, no token.
        let Step::Many(parts) = a.on_message(VpUp::Ghost { hash: runs[1].1 }, 0) else { panic!() };
        let mut ghost = Vec::new();
        for p in parts {
            let VpDown::GhostPart { offset, data, .. } = p else { panic!() };
            assert_eq!(offset as usize, ghost.len());
            ghost.extend(data);
        }
        let ghost = String::from_utf8(ghost).unwrap();
        assert!(ghost.contains("inputs=0") && !ghost.contains("attempt=") && !ghost.contains("\nI "), "{ghost}");
        assert_eq!(
            a.on_message(VpUp::Ghost { hash: [3; 32] }, 0),
            Step::Reply(VpDown::Refused(VpRefusal::NoGhost))
        );
        // Unknown trials and boards.
        assert_eq!(
            a.on_message(VpUp::StartAttempt { trial: "tt-4701-f.c9".into() }, 0),
            Step::Reply(VpDown::Refused(VpRefusal::UnknownTrial))
        );
        assert!(board(&mut a, "tt-4001-b.c2").is_empty());
    }

    #[test]
    fn runs_not_bound_to_this_keys_open_attempt_at_this_trial_are_refused() {
        let clock = clock_at(DAY, 23 * 3600);
        let (sh, stub) = trial_server(clock.clone());
        let (ann, eve) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
        let mut a = signed_in(&sh, &ann, [1; 32]);
        let mut e = signed_in(&sh, &eve, [2; 32]);
        let ins = inputs(1, 40);
        let trial = "tt-4701-f.c3";
        // No token, a token nobody gave, another key's token.
        assert_eq!(refusal(&submit(&mut a, &ann, &trial_run(None, "", &refs(&ins), Some(1)), 0)), VpRefusal::NoAttempt);
        assert_eq!(
            refusal(&submit(&mut a, &ann, &trial_run(Some(&[9; 32]), "", &refs(&ins), Some(1)), 0)),
            VpRefusal::AttemptUnknown
        );
        let tok = attempt(&mut a, trial);
        assert_eq!(
            refusal(&submit(&mut e, &eve, &trial_run(Some(&tok), "", &refs(&ins), Some(1)), 0)),
            VpRefusal::AttemptUnknown
        );
        // Not the trial: a free-roam run, a race, another car class, other settings, a ghost.
        for (from, to, word) in [
            ("mode=race", "mode=world", "free-roam"),
            ("race=tt-4701-f", "race=custom7", "not a time trial"),
            ("car=240SX", "car=RX8", "class 2"),
            (" inputs=1", " settings=free-purge inputs=1", "free-purge"),
            (" inputs=1", " inputs=0", "no inputs"),
        ] {
            let run = String::from_utf8(trial_run(Some(&tok), "", &refs(&ins), Some(1))).unwrap().replacen(from, to, 1);
            match refusal(&submit(&mut a, &ann, run.as_bytes(), 0)) {
                VpRefusal::NotTheTrial { why } => assert!(why.contains(word), "{why}"),
                r => panic!("{r:?}"),
            }
        }
        // Used once only.
        let run = trial_run(Some(&tok), "", &refs(&ins), Some(1000));
        stored(&submit(&mut a, &ann, &run, 0));
        assert_eq!(refusal(&submit(&mut a, &ann, &trial_run(Some(&tok), " sound=1", &refs(&ins), Some(1)), 0)), VpRefusal::AttemptUsed);
        // A daily attempt ends with its day (and a grace): after it, refused; the next day's daily is another trial.
        let daily = attempt(&mut a, "daily-20261216");
        let spec = crate::trials::sample_catalog().daily(DAY).unwrap();
        let drun = String::from_utf8(trial_run(Some(&daily), "", &refs(&ins), Some(1)))
            .unwrap()
            .replace("race=tt-4701-f track=4701", &format!("race={} track={}", spec.route, spec.track))
            .replace("car=240SX", if spec.class == 2 { "car=RX8" } else { "car=240SX" });
        clock.store(i64::from(DAY + 1) * crate::trials::DAY_S + 16 * 60, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(refusal(&submit(&mut a, &ann, drun.as_bytes(), 0)), VpRefusal::AttemptExpired);
        assert_eq!(
            a.on_message(VpUp::StartAttempt { trial: "daily-20261216".into() }, 0),
            Step::Reply(VpDown::Refused(VpRefusal::UnknownTrial)),
            "yesterday's daily run takes no attempts"
        );
        assert!(matches!(
            a.on_message(VpUp::StartAttempt { trial: "daily-20261217".into() }, 0),
            Step::Reply(VpDown::Attempt { .. })
        ));
        stub.run_all();
        assert_eq!(sh.store().result(&Sha256::digest(&run).into()).unwrap().unwrap().value, Some(1000));
    }

    #[test]
    fn a_forged_unfinished_or_copied_run_stays_off_the_board() {
        let (sh, stub) = trial_server(clock_at(DAY, 0));
        let (ann, eve) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
        let mut a = signed_in(&sh, &ann, [1; 32]);
        let mut e = signed_in(&sh, &eve, [2; 32]);
        let trial = "tt-4701-f.c3";
        let ins = inputs(3, 100);
        let ta = attempt(&mut a, trial);
        let real = stored(&submit(&mut a, &ann, &trial_run(Some(&ta), "", &refs(&ins), Some(50_000)), 0));
        stub.run_all();
        // Eve: a forged run (differs), one that never finishes, Ann's inputs under her own token, and Ann's inputs
        // with a few ticks changed.
        let mut forged = trial_run(Some(&attempt(&mut e, trial)), "", &refs(&inputs(4, 100)), Some(10_000));
        forged.splice(forged.len() - 11..forged.len() - 11, b"X differs\n".iter().copied());
        let forged = stored(&submit(&mut e, &eve, &forged, 0));
        let t1 = attempt(&mut e, trial);
        let unfinished = stored(&submit(&mut e, &eve, &trial_run(Some(&t1), "", &refs(&inputs(6, 100)), None), 0));
        let t2 = attempt(&mut e, trial);
        let copy = stored(&submit(&mut e, &eve, &trial_run(Some(&t2), "", &refs(&ins), Some(50_000)), 0));
        let mut near = ins.clone();
        for i in [10, 40, 70, 99] {
            near[i] = format!("I {i} 0.016666668 1 0 0 0.5");
        }
        let t3 = attempt(&mut e, trial);
        let near = stored(&submit(&mut e, &eve, &trial_run(Some(&t3), "", &refs(&near), Some(49_000)), 0));
        stub.run_all();
        let mut words = |h| match status(&mut e, h) {
            RunState::Refused { note } => note,
            other => panic!("{other:?}"),
        };
        assert!(words(forged).contains("differs at tick 7"));
        assert!(words(unfinished).contains("did not finish"));
        assert!(words(copy).contains("another player's earlier run"));
        let n = words(near);
        assert!(n.contains("96% of its inputs"), "{n}");
        assert_eq!(board(&mut e, trial).iter().map(|r| r.run).collect::<Vec<_>>(), vec![real]);
        // A copy submitted while the original still waits for its verdict is caught too.
        let ins2 = inputs(11, 100);
        let t4 = attempt(&mut a, trial);
        stored(&submit(&mut a, &ann, &trial_run(Some(&t4), "", &refs(&ins2), Some(48_000)), 0));
        let t5 = attempt(&mut e, trial);
        let early = stored(&submit(&mut e, &eve, &trial_run(Some(&t5), "", &refs(&ins2), Some(48_000)), 0));
        let mut jobs = std::mem::take(&mut *lock(&stub.held));
        let (run, set, done) = jobs.pop().unwrap();
        lock(&stub.held).push((run, set, done));
        stub.run_all();
        assert!(matches!(status(&mut e, early), RunState::Refused { note } if note.contains("another player's")));
        *lock(&stub.held) = jobs;
        stub.run_all();
        // Nothing of a refused run can be fetched as a ghost.
        assert_eq!(e.on_message(VpUp::Ghost { hash: copy }, 0), Step::Reply(VpDown::Refused(VpRefusal::NoGhost)));
    }

    #[test]
    fn a_full_verify_queue_says_slow_down_and_gives_the_attempt_back() {
        let (sh, stub) = trial_server(clock_at(DAY, 0));
        let ann = PlayerKey::generate().unwrap();
        let mut a = signed_in(&sh, &ann, [1; 32]);
        let tok = attempt(&mut a, "tt-4701-f.c3");
        let run = trial_run(Some(&tok), "", &refs(&inputs(1, 10)), Some(9_000));
        stub.busy.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(matches!(refusal(&submit(&mut a, &ann, &run, 0)), VpRefusal::SlowDown { .. }));
        assert_eq!(sh.verifying(), 0);
        stub.busy.store(false, std::sync::atomic::Ordering::SeqCst);
        let h = stored(&submit(&mut a, &ann, &run, 1_000_000));
        assert_eq!(sh.verifying(), 1);
        // A run left without a result (as after a stop) is queued again once, not twice.
        sh.requeue_pending();
        assert_eq!(lock(&stub.held).len(), 1);
        stub.run_all();
        assert_eq!(sh.verifying(), 0);
        assert_eq!(status(&mut a, h), RunState::Verified { ms: 9_000, mark: Mark::Verified });
        // A server without trials answers the trial messages with a refusal.
        let plain = shared(VpConfig::default());
        let mut p = signed_in(&plain, &ann, [2; 32]);
        assert_eq!(p.on_message(VpUp::Trials { from: 0 }, 0), Step::Reply(VpDown::Refused(VpRefusal::UnknownTrial)));
    }

    #[test]
    fn attempts_are_rate_limited_and_capped_per_key() {
        let (sh, _stub) = trial_server(clock_at(DAY, 0));
        let ann = PlayerKey::generate().unwrap();
        let mut a = signed_in(&sh, &ann, [1; 32]);
        for _ in 0..20 {
            attempt(&mut a, "tt-4701-f.c3");
        }
        assert!(matches!(
            a.on_message(VpUp::StartAttempt { trial: "tt-4701-f.c3".into() }, 0),
            Step::Reply(VpDown::Refused(VpRefusal::SlowDown { .. }))
        ));
        // The burst refills (120 an hour); the open attempts stop at 50.
        let mut t = 0u64;
        let mut n = 20;
        loop {
            t += 30_000_000;
            match a.on_message(VpUp::StartAttempt { trial: "tt-4701-f.c3".into() }, t) {
                Step::Reply(VpDown::Attempt { .. }) => n += 1,
                Step::Reply(VpDown::Refused(VpRefusal::Full)) => break,
                Step::Close(_) => {
                    a = signed_in(&sh, &ann, [n as u8; 32]);
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(n, 50);
    }

    /// Streams `lines` live on `s` for `tok`, six to a message, the message of ticks up to `t` arriving at
    /// `arrive(t's run time)` (s from the server's start).
    fn witness(s: &mut Session, tok: [u8; 32], lines: &[String], arrive: impl Fn(f64) -> f64) -> VpDown {
        assert!(matches!(s.on_message(VpUp::Witness { token: tok }, 0), Step::Reply(VpDown::Watching { .. })));
        for (i, batch) in lines.chunks(6).enumerate() {
            let run = (i * 6 + batch.len()) as f64 / 60.0;
            let text: String = batch.iter().map(|l| format!("{l}\n")).collect();
            assert_eq!(s.on_message(VpUp::Inputs { lines: text }, (arrive(run) * 1e6) as u64), Step::Quiet);
        }
        match s.on_message(VpUp::WitnessEnd, (arrive(lines.len() as f64 / 60.0) * 1e6) as u64) {
            Step::Reply(v @ VpDown::WitnessVerdict { .. }) => v,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_run_whose_inputs_came_live_in_time_is_witnessed_and_others_only_verified() {
        let (sh, stub) = trial_server(clock_at(DAY, 3600));
        let trial = "tt-4701-f.c3";
        let ann = PlayerKey::generate().unwrap();
        let mut a = signed_in(&sh, &ann, [1; 32]);
        // 20 s of inputs at 60 Hz.
        let ins = inputs(3, 1200);
        let run = |tok: &[u8; 32], ins: &[String]| trial_run(Some(tok), "", &refs(ins), Some(20_000));
        // In time with the clock (a steady 80 ms behind it): witnessed.
        let tok = attempt(&mut a, trial);
        let v = witness(&mut a, tok, &ins, |r| 1.0 + r + 0.08);
        assert_eq!(v, VpDown::WitnessVerdict { token: tok, kept: true, note: String::new() });
        let live = stored(&submit(&mut a, &ann, &run(&tok, &ins), 0));
        // Driven at half speed: the stream says why, the run is still verified.
        let tok = attempt(&mut a, trial);
        let slow_ins = inputs(4, 1200);
        let VpDown::WitnessVerdict { kept: false, note, .. } = witness(&mut a, tok, &slow_ins, |r| 30.0 + 2.0 * r)
        else {
            panic!()
        };
        assert!(note.contains("behind the clock"), "{note}");
        let slow = stored(&submit(&mut a, &ann, &run(&tok, &slow_ins), 0));
        // In time, but the run submitted has other inputs than the ones that came live.
        let tok = attempt(&mut a, trial);
        let VpDown::WitnessVerdict { kept: true, .. } = witness(&mut a, tok, &inputs(5, 1200), |r| 80.0 + r) else {
            panic!()
        };
        let other = stored(&submit(&mut a, &ann, &run(&tok, &inputs(6, 1200)), 0));
        // No stream at all.
        let tok = attempt(&mut a, trial);
        let plain = stored(&submit(&mut a, &ann, &run(&tok, &inputs(7, 1200)), 0));
        stub.run_all();
        assert_eq!(status(&mut a, live), RunState::Verified { ms: 20_000, mark: Mark::Witnessed });
        for h in [slow, other, plain] {
            assert_eq!(status(&mut a, h), RunState::Verified { ms: 20_000, mark: Mark::Verified });
        }
        let rows = board(&mut a, trial);
        assert_eq!((rows.len(), rows[0].mark), (1, Mark::Witnessed), "the board shows the best run's mark");
        // Out of order: inputs or an end without a witness, a second witness; an unknown or used token.
        let mut b = signed_in(&sh, &ann, [2; 32]);
        let used = b.on_message(VpUp::Witness { token: tok }, 0);
        assert_eq!(used, Step::Reply(VpDown::Refused(VpRefusal::AttemptUsed)));
        let unknown = b.on_message(VpUp::Witness { token: [9; 32] }, 0);
        assert_eq!(unknown, Step::Reply(VpDown::Refused(VpRefusal::AttemptUnknown)));
        let t2 = attempt(&mut b, trial);
        assert!(matches!(b.on_message(VpUp::Witness { token: t2 }, 0), Step::Reply(VpDown::Watching { .. })));
        assert_eq!(b.on_message(VpUp::Witness { token: t2 }, 0), Step::Close(VpDown::Refused(VpRefusal::OutOfOrder)));
        let mut c = signed_in(&sh, &ann, [3; 32]);
        let l = VpUp::Inputs { lines: "I 0 0.016666668 1 0 0 0\n".into() };
        assert_eq!(c.on_message(l, 0), Step::Close(VpDown::Refused(VpRefusal::OutOfOrder)));
        let mut d = signed_in(&sh, &ann, [4; 32]);
        assert_eq!(d.on_message(VpUp::WitnessEnd, 0), Step::Close(VpDown::Refused(VpRefusal::OutOfOrder)));
    }

    /// A witnessed run keeps its mark through the game's fallbacks: an upload given back by a full verify queue and
    /// sent again, or one sent again on a new connection while the first upload of the same run is still being
    /// stored (that upload must not take the mark on its way, and either one landing second is told the run is in).
    #[test]
    fn a_witnessed_run_sent_again_after_a_refused_upload_stays_witnessed() {
        let (sh, stub) = trial_server(clock_at(DAY, 3600));
        let trial = "tt-4701-f.c3";
        let ann = PlayerKey::generate().unwrap();
        let mut a = signed_in(&sh, &ann, [1; 32]);
        let ins = inputs(3, 1200);
        let run = |tok: &[u8; 32]| trial_run(Some(tok), "", &refs(&ins), Some(20_000));
        // A full verify queue: the upload is given back, the player sends it again (here on a new connection).
        let tok = attempt(&mut a, trial);
        let v = witness(&mut a, tok, &ins, |r| 1.0 + r + 0.08);
        assert_eq!(v, VpDown::WitnessVerdict { token: tok, kept: true, note: String::new() });
        stub.busy.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(matches!(refusal(&submit(&mut a, &ann, &run(&tok), 0)), VpRefusal::SlowDown { .. }));
        stub.busy.store(false, std::sync::atomic::Ordering::SeqCst);
        let mut b = signed_in(&sh, &ann, [2; 32]);
        let queued = stored(&submit(&mut b, &ann, &run(&tok), 0));
        // Two uploads of one run: the first checked (its witness matched) but not yet stored when the second gets in.
        let tok2 = attempt(&mut a, trial);
        let ins2 = inputs(4, 1200);
        let run2 = trial_run(Some(&tok2), "", &refs(&ins2), Some(20_000));
        let VpDown::WitnessVerdict { kept: true, .. } = witness(&mut a, tok2, &ins2, |r| 40.0 + r) else { panic!() };
        assert!(sh.is_witnessed(&tok2, &ann.public(), std::str::from_utf8(&run2).unwrap()), "the first upload");
        let mut c = signed_in(&sh, &ann, [3; 32]);
        let raced = stored(&submit(&mut c, &ann, &run2, 0));
        // The first upload lands late: the run is in, so it is answered as stored (not new), and another run under
        // that attempt is still refused.
        let late = submit(&mut a, &ann, &run2, 0);
        assert_eq!(late.last(), Some(&Step::Reply(VpDown::RunStored { hash: raced, new: false })));
        let other = trial_run(Some(&tok2), " sound=1", &refs(&ins2), Some(20_000));
        assert_eq!(refusal(&submit(&mut a, &ann, &other, 0)), VpRefusal::AttemptUsed);
        stub.run_all();
        for h in [queued, raced] {
            assert_eq!(status(&mut b, h), RunState::Verified { ms: 20_000, mark: Mark::Witnessed });
        }
        assert!(lock(&sh.witnessed).is_empty(), "streams are used up once their runs are in");
    }
}
