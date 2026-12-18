//! The verified-play protocol (`ob-server --verified`, 0.12): a player signs in with a key of their own, made on their
//! PC for this one server, and submits run files, which the server keeps by content hash.
//!
//! A connection of its own (ALPN [`VERIFIED_ALPN`]; a game's server and a meeting server do not answer it), one
//! bidirectional stream, frames as the room protocol's ([`crate::codec`]: a `u16` length, then postcard, at most
//! [`crate::MAX_CONTROL`] bytes; every message decoded through [`crate::codec::decode_control`] has passed
//! [`crate::Validate`]):
//!
//! 1. The client opens the stream with [`VpUp::Hello`] (its protocol version); the server answers
//!    [`VpDown::Challenge`]: its protocol version, a fresh random nonce and its run size cap (or refuses another
//!    version).
//! 2. The client answers [`VpUp::SignIn`]: its public key, a display name and a signature over [`sign_in_message`],
//!    which covers the TLS session's exported key material, the server certificate's SHA-256 and the nonce. A
//!    signature therefore proves the key on this connection to this server only: replayed on another connection, or
//!    relayed by a server in the middle (which has another certificate and another TLS session), it does not verify.
//! 3. For each run: [`VpUp::SubmitRun`] (size, SHA-256 of the bytes, a signature over [`run_message`]); the server
//!    answers [`VpDown::SendRun`] or [`VpDown::Refused`]; after `SendRun` the client sends the bytes as
//!    [`VpUp::RunPart`]s (each at most [`RUN_PART`] bytes) and the server answers [`VpDown::RunStored`] once the last
//!    byte matched the hash, or refuses.
//!
//! 4. Trials (#733, on a server that offers them): [`VpUp::Trials`] lists the time trials and today's daily run
//!    ([`TrialInfo`], in pages), [`VpUp::Classes`] the cars of each class; [`VpUp::StartAttempt`] gives the player an
//!    attempt token for one trial ([`VpDown::Attempt`]). The run the player then records names the token in its header
//!    (`attempt=` and the token's 64 hex digits, [`ATTEMPT_KEY`]) and is submitted as above; the server checks the
//!    token (this key's, this trial's, unused, in its time) and the header against the trial before it stores the run,
//!    then queues it for the verify worker. [`VpUp::RunStatus`] asks how a run fared ([`RunState`]); [`VpUp::Board`]
//!    reads a trial's board (best verified time per key, [`BoardRow`]); [`VpUp::Ghost`] fetches a board run's ghost:
//!    its positions only, no inputs, so a ghost never verifies as anyone's run.
//!
//! 5. Witnessed runs (#732, version 2): right after its attempt token, the client may send [`VpUp::Witness`] for it and
//!    then stream the run's input lines ([`VpUp::Inputs`], the `I` lines exactly as the run file carries them) while
//!    the player drives. The server stamps each arrival with its own clock and checks that the inputs keep pace with
//!    real time (the ticks' `dt` against its clock, within an allowance for latency, jitter and a short drop).
//!    [`VpUp::WitnessEnd`] closes the stream and is answered [`VpDown::WitnessVerdict`]. A run submitted afterwards
//!    whose input lines are exactly the ones streamed, and whose stream kept pace, gets the mark
//!    [`Mark::Witnessed`] once it verifies; any other run of the attempt is [`Mark::Verified`] as before.
//!
//! No cryptography here: the byte strings to sign are built here (so the spec and its test vectors have one source)
//! and ob-net signs and verifies them (Ed25519, ring).

use serde::{Deserialize, Serialize};

/// The ALPN name of a verified-play connection.
pub const VERIFIED_ALPN: &[u8] = b"overbright-vp/1";

/// The verified-play protocol's version (independent of the room protocol's [`crate::PROTOCOL_VERSION`]).
pub const VERIFIED_VERSION: u16 = 2;

/// The most run bytes one [`VpUp::RunPart`] carries.
pub const RUN_PART: usize = 3072;

/// The most bytes a run may have under this protocol (a server's own cap, sent in the challenge, is usually lower).
pub const MAX_RUN_BYTES: u32 = 16 * 1024 * 1024;

/// The TLS exporter label of the sign-in (RFC 8446 7.5): the 32 bytes both ends derive from their session.
pub const SIGN_IN_EXPORT_LABEL: &[u8] = b"EXPORTER-overbright-vp-sign-in";

/// The first bytes of a signed sign-in, so a signature made for anything else never passes as one.
pub const SIGN_IN_DOMAIN: &[u8] = b"overbright verified-play sign-in v1\0";

/// The first bytes of a signed run submission.
pub const RUN_DOMAIN: &[u8] = b"overbright verified-play run v1\0";

/// The run header's key that names the attempt token (`attempt=` and 64 lowercase hex digits).
pub const ATTEMPT_KEY: &str = "attempt";

/// The most bytes of input lines one [`VpUp::Inputs`] carries.
pub const INPUTS_PART: usize = 3072;

/// The most trials one [`VpDown::TrialList`] carries.
pub const TRIALS_PAGE: usize = 16;

/// The most rows one [`VpDown::BoardPage`] carries.
pub const BOARD_PAGE: usize = 20;

/// The most classes in [`VpDown::ClassList`], and cars in one class.
pub const MAX_CLASSES: usize = 4;
pub const MAX_CLASS_CARS: usize = 32;

/// The longest trial id, car name and settings words (ASCII).
pub const TRIAL_ID_CHARS: usize = 24;
pub const CAR_CHARS: usize = 16;
pub const SETTINGS_CHARS: usize = 120;

/// The longest note in plain words ([`RunState::Refused`], [`VpRefusal::NotTheTrial`]).
pub const NOTE_CHARS: usize = 200;

/// One trial on offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrialInfo {
    /// The trial's id: `tt-<track>-<f|b>.c<class>` for a time trial, `daily-<yyyymmdd>` for the daily run.
    pub id: String,
    /// The run's race id (its header's `race=`): `tt-<track>-<f|b>`.
    pub route: String,
    /// The game's track number and the direction.
    pub track: u16,
    pub backward: bool,
    /// Laps (the run's `laps=`).
    pub laps: u32,
    /// The car class: any car of it ([`VpUp::Classes`]) may drive the trial.
    pub class: u8,
    /// The world clock the trial starts at (the run's `clock=`, whole seconds); None: the game's own.
    pub clock: Option<u32>,
    /// The gameplay settings the run must be recorded with (its `settings=`; empty: all native).
    pub settings: String,
    /// When attempts open and close (Unix seconds; `closes` 0: open-ended).
    pub opens: i64,
    pub closes: i64,
    /// The daily run.
    pub daily: bool,
}

/// The cars of one class.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CarClass {
    pub class: u8,
    pub cars: Vec<String>,
}

/// How a run on a board was checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    /// Re-simulated from its inputs after it was recorded.
    Verified,
    /// Re-simulated, and its inputs reached the server live as they were driven (#732).
    Witnessed,
}

/// One row of a board: a player's best verified run of the trial.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardRow {
    /// 1-based; equal times share a place.
    pub place: u32,
    pub name: String,
    /// The first 8 bytes of the player's key (two players of one name stay apart).
    pub key: [u8; 8],
    /// The re-simulated finish time, milliseconds.
    pub ms: u64,
    pub mark: Mark,
    /// The run (its SHA-256): the ghost to fetch.
    pub run: [u8; 32],
}

/// How a submitted run fared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RunState {
    /// No attempt run of that hash here.
    Unknown,
    /// Waiting for the verify worker, or being re-simulated.
    Queued,
    /// Re-simulated identical and finished: on the board with this time.
    Verified { ms: u64, mark: Mark },
    /// Not on the board, in plain words.
    Refused { note: String },
}

/// An Ed25519 signature (64 bytes, in two halves: serde's arrays stop at 32).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Signature(pub [u8; 32], pub [u8; 32]);

impl Signature {
    pub fn from_bytes(b: &[u8; 64]) -> Self {
        let mut a = [0u8; 32];
        let mut c = [0u8; 32];
        a.copy_from_slice(&b[..32]);
        c.copy_from_slice(&b[32..]);
        Self(a, c)
    }

    pub fn to_bytes(&self) -> [u8; 64] {
        let mut out = [0u8; 64];
        out[..32].copy_from_slice(&self.0);
        out[32..].copy_from_slice(&self.1);
        out
    }
}

/// Client to server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VpUp {
    /// The first message: the client's protocol version.
    Hello { version: u16 },
    /// The answer to the challenge. `key`: the player's Ed25519 public key for this server; `name`: the display name
    /// boards show (1 to [`crate::limits::NAME_CHARS`] characters, no control characters).
    SignIn { key: [u8; 32], name: String, sig: Signature },
    /// Announces a run: its size in bytes (1 to [`MAX_RUN_BYTES`]), its SHA-256, and the signature over
    /// [`run_message`].
    SubmitRun { size: u32, hash: [u8; 32], sig: Signature },
    /// The next bytes of the announced run (1 to [`RUN_PART`]).
    RunPart(Vec<u8>),
    /// The client is done.
    Bye,
    /// The trials on offer, from the `from`-th (pages of [`TRIALS_PAGE`]).
    Trials { from: u16 },
    /// The cars of each class.
    Classes,
    /// An attempt token for the trial `trial` (a [`TrialInfo::id`]).
    StartAttempt { trial: String },
    /// How the run of this hash fared.
    RunStatus { hash: [u8; 32] },
    /// The board of `trial` from the `from`-th row (pages of [`BOARD_PAGE`]).
    Board { trial: String, from: u32 },
    /// The ghost of a board's run (its hash): answered with [`VpDown::GhostPart`]s, the whole ghost.
    Ghost { hash: [u8; 32] },
    /// Witness the attempt of this token live (#732, version 2): the inputs of its run follow as they are driven.
    /// Answered [`VpDown::Watching`] or refused (the token must be this key's, unused and in its time).
    Witness { token: [u8; 32] },
    /// The next input lines of the witnessed run: `I` records exactly as the run file writes them, each ended by a
    /// newline, in tick order (1 to [`INPUTS_PART`] bytes, printable ASCII and newlines). Not answered.
    Inputs { lines: String },
    /// The witnessed run's inputs are complete (the run finished): answered [`VpDown::WitnessVerdict`].
    WitnessEnd,
}

/// Why the server said no. A refusal of the sign-in ends the connection; a refusal of a run does not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VpRefusal {
    /// The server speaks this version.
    Version { server: u16 },
    /// The signature does not verify (another connection's, another server's, another key's, or forged).
    BadSignature,
    /// A run before the sign-in, a part nobody announced, or the like.
    OutOfOrder,
    /// The run is larger than the server's cap (bytes).
    TooLarge { max: u32 },
    /// Too many messages or runs: try again after this many milliseconds.
    SlowDown { retry_ms: u32 },
    /// The bytes did not match the announced hash.
    HashMismatch,
    /// Not a run file (a run file is UTF-8 text whose first line is its `OBSIM` header).
    NotARun,
    /// The server's store is full, or this key holds as many runs as the server keeps per player.
    Full,
    /// This server offers no trials, or no trial of that id is open now.
    UnknownTrial,
    /// The run names no attempt token (`attempt=`), and this server keeps only trial attempts.
    NoAttempt,
    /// The run's attempt token is not one this server gave this key.
    AttemptUnknown,
    /// The attempt token was used by an earlier submission.
    AttemptUsed,
    /// The attempt's time is over (a daily run's attempt ends with its day).
    AttemptExpired,
    /// The run is not the trial its attempt was for (another route, car, laps, clock, settings, or not a time trial at
    /// all): the reason in plain words.
    NotTheTrial { why: String },
    /// No ghost of that run here (only a board's verified runs have one).
    NoGhost,
    /// The operator has banned this key (#735). Refused at the sign-in, which ends the connection.
    Banned,
}

/// Server to client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VpDown {
    /// The answer to the hello: the server's version, a fresh nonce to sign, and its cap on a run's size.
    Challenge {
        version: u16,
        nonce: [u8; 32],
        max_run: u32,
    },
    /// Signed in. `new_player`: the server had not seen this key before.
    SignedIn {
        new_player: bool,
    },
    /// Send the announced run's bytes.
    SendRun,
    /// The run is stored (`new` false: the same bytes were stored before, by this player or another).
    RunStored {
        hash: [u8; 32],
        new: bool,
    },
    Refused(VpRefusal),
    /// A page of the trials on offer: `total` in all, `day` the server's day (days since 1970-01-01, UTC).
    TrialList { from: u16, total: u16, day: u32, trials: Vec<TrialInfo> },
    /// The cars of each class.
    ClassList(Vec<CarClass>),
    /// An attempt at `trial`: record the run with `attempt=<token in hex>` and submit it before `expires` (Unix
    /// seconds).
    Attempt { trial: String, token: [u8; 32], expires: i64 },
    /// How the run of `hash` fared.
    Status { hash: [u8; 32], state: RunState },
    /// A page of a board: `total` rows in all.
    BoardPage { trial: String, from: u32, total: u32, rows: Vec<BoardRow> },
    /// Bytes `offset..` of a ghost `total` bytes long (at most [`RUN_PART`] a part).
    GhostPart { hash: [u8; 32], offset: u32, total: u32, data: Vec<u8> },
    /// The answer to [`VpUp::Witness`]: the server watches the attempt of `token`; `slack_ms` is how far (ms) the
    /// inputs may fall behind or run ahead of its clock before the run is no longer witnessed.
    Watching { token: [u8; 32], slack_ms: u32 },
    /// The answer to [`VpUp::WitnessEnd`]: whether the inputs kept pace with the server's clock (`kept`), and when
    /// not, why in plain words (at most [`NOTE_CHARS`]). A kept stream marks the attempt's run witnessed once it is
    /// submitted with exactly these inputs and verifies.
    WitnessVerdict { token: [u8; 32], kept: bool, note: String },
}

/// The run header's attempt token, if it has one: Ok(None) when the header has no `attempt=`, Err when it has a
/// malformed one or more than one.
pub fn attempt_of_header(line: &str) -> Result<Option<[u8; 32]>, &'static str> {
    let mut found = None;
    for word in line.split(' ').skip(1) {
        let Some(v) = word.strip_prefix(ATTEMPT_KEY).and_then(|r| r.strip_prefix('=')) else { continue };
        if found.is_some() {
            return Err("two attempt tokens");
        }
        if v.len() != 64 || !v.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
            return Err("a malformed attempt token");
        }
        let mut t = [0u8; 32];
        for (i, b) in t.iter_mut().enumerate() {
            *b = u8::from_str_radix(&v[2 * i..2 * i + 2], 16).map_err(|_| "a malformed attempt token")?;
        }
        found = Some(t);
    }
    Ok(found)
}

/// The header word that names `token` (`attempt=` and its hex).
pub fn attempt_word(token: &[u8; 32]) -> String {
    let mut s = String::with_capacity(ATTEMPT_KEY.len() + 65);
    s.push_str(ATTEMPT_KEY);
    s.push('=');
    for b in token {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// The bytes a client signs to sign in: [`SIGN_IN_DOMAIN`], the 32 bytes of the TLS exporter
/// ([`SIGN_IN_EXPORT_LABEL`], empty context), the SHA-256 of the server's certificate, the challenge's nonce and the
/// player's public key.
pub fn sign_in_message(export: &[u8; 32], server_cert_hash: &[u8; 32], nonce: &[u8; 32], key: &[u8; 32]) -> Vec<u8> {
    let mut m = Vec::with_capacity(SIGN_IN_DOMAIN.len() + 128);
    m.extend_from_slice(SIGN_IN_DOMAIN);
    m.extend_from_slice(export);
    m.extend_from_slice(server_cert_hash);
    m.extend_from_slice(nonce);
    m.extend_from_slice(key);
    m
}

/// The bytes a client signs to submit a run: [`RUN_DOMAIN`], the SHA-256 of the server's certificate, the run's
/// SHA-256 and its size (`u32` little-endian). Bound to the server, not to the connection: the server keeps it beside
/// the run as the player's own claim to it.
pub fn run_message(server_cert_hash: &[u8; 32], run_hash: &[u8; 32], size: u32) -> Vec<u8> {
    let mut m = Vec::with_capacity(RUN_DOMAIN.len() + 68);
    m.extend_from_slice(RUN_DOMAIN);
    m.extend_from_slice(server_cert_hash);
    m.extend_from_slice(run_hash);
    m.extend_from_slice(&size.to_le_bytes());
    m
}

/// Whether `lines` is a well-formed [`VpUp::Inputs`] payload: 1 to [`INPUTS_PART`] bytes of printable ASCII lines,
/// each starting `I ` and ended by a newline.
pub fn inputs_ok(lines: &str) -> bool {
    !lines.is_empty()
        && lines.len() <= INPUTS_PART
        && lines.ends_with('\n')
        && lines.bytes().all(|c| c == b'\n' || (b' '..=b'~').contains(&c))
        && lines.split_terminator('\n').all(|l| l.starts_with("I "))
}

/// Whether `bytes` look like a run file: UTF-8 with no NUL, whose first line is the `OBSIM` header
/// (docs/modding/asset-format/runs.md). The server stores nothing else; whether the run re-simulates is the verify
/// worker's question.
pub fn looks_like_run(bytes: &[u8]) -> bool {
    bytes.starts_with(b"OBSIM ") && !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok()
}
