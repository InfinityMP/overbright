//! The admin protocol (Studio Live, #1079): an operator watches and moderates a running `ob-server`. The spec, with a
//! vector for every message: docs/developing/admin-protocol.md (`tests/admin_spec.rs` checks it).
//!
//! Its own version ([`ADMIN_VERSION`]), independent of the room protocol's [`crate::PROTOCOL_VERSION`], and two
//! transports carrying the same frames:
//! - **the local socket** (default; `admin-socket`): a Unix socket in a folder only the server's user (and an
//!   operator-named group) can open; the kernel says who the peer is, so there is no sign-in. Remote operators reach it
//!   through an SSH tunnel (`ssh -L local.sock:/run/ob-server/admin.sock`).
//! - **operator keys over the game's own UDP port** (off unless the operator names a keys file): a QUIC connection with
//!   the ALPN [`ADMIN_ALPN`]; the operator proves an Ed25519 key of their own by signing [`sign_in_message`].
//!
//! Frames as the room protocol's ([`crate::codec`]: a `u16` little-endian length, then postcard), with caps of their
//! own: at most [`limits::PRE_AUTH_FRAME`] bytes before a remote operator has proved its key, [`limits::MAX_FRAME`]
//! after. [`decode_up`] and [`decode_down`] are the decoders; whatever they return has passed [`Validate`].
//!
//! The flow: [`AdminUp::Hello`] → [`AdminDown::Welcome`] (local: with the peer's role; remote: with a nonce to sign
//! and no role) → remote only: [`AdminUp::Prove`] → [`AdminDown::SignedIn`]. Then requests, each with a client-chosen
//! `id` that its answer (or its [`AdminDown::Refused`]) echoes; [`AdminDown::Event`]s (after [`AdminUp::Subscribe`])
//! carry no id. [`AdminUp::Bye`] or closing the stream ends the session.
//!
//! What the protocol cannot do, on purpose: run anything, read or write files, change settings. Its verbs are queries
//! and the moderation actions; every action needs a [`Reason`] and is undoable for [`DEFAULT_UNDO_SECS`] (the
//! server's `admin-undo-minutes`). No message carries a player's address.
//!
//! No I/O and no cryptography here: the bytes to sign are built here (one source for the spec's vectors) and the
//! server and the client (`ob-admin`) sign and verify them.

use crate::Validate;
use crate::codec::{DecodeError, FrameReader, decode_capped, encode_frame_capped};
use crate::validate::remote_text_ok;
use serde::{Deserialize, Serialize};

pub use crate::verified::Signature;

/// The ALPN name of a remote admin connection. A server offers it only when remote admin is on; a game never
/// offers it.
pub const ADMIN_ALPN: &[u8] = b"overbright-admin/1";

/// The admin protocol's version (independent of the room protocol's and verified play's).
pub const ADMIN_VERSION: u16 = 1;

/// The TLS exporter label of a remote sign-in (RFC 8446 7.5): the 32 bytes both ends derive from their session.
pub const SIGN_IN_EXPORT_LABEL: &[u8] = b"EXPORTER-overbright-admin";

/// The first bytes of a signed admin sign-in, so no player-key or verified-play signature passes as one, and back.
pub const SIGN_IN_DOMAIN: &[u8] = b"overbright admin sign-in v1\0";

/// The undo window the server keeps by default (`admin-undo-minutes`, 10): an action takes effect at once and can be
/// reversed exactly within it.
pub const DEFAULT_UNDO_SECS: u32 = 600;

/// The longest ban a moderator may give (30 days); longer timed bans and permanent ones are the local owner's.
pub const MODERATOR_MAX_BAN_SECS: u32 = 30 * 86_400;

/// A time that never comes: a mute or a ban "until lifted" ([`MuteRow::until_ms`], [`PlayerRow::muted_until`]).
pub const FOREVER: u64 = u64::MAX;

/// The caps the validators check, and the rate limits' defaults (the server enforces those; they are here so the
/// spec, the server and the client name one number).
pub mod limits {
    /// The most bytes of one admin message (a frame's payload) once the session is open: the most a `u16` frame header
    /// can say.
    pub const MAX_FRAME: usize = 65_535;
    /// The most bytes of a message before a remote operator has proved its key (`Hello`, `Prove`).
    pub const PRE_AUTH_FRAME: usize = 512;
    /// Seconds from a remote handshake to an accepted proof.
    pub const AUTH_TIMEOUT_SECS: u32 = 5;
    /// A reason's text, characters (at least [`REASON_MIN_CHARS`]).
    pub const REASON_CHARS: usize = 200;
    /// The shortest reason, characters after trimming.
    pub const REASON_MIN_CHARS: usize = 3;
    /// A case note, characters.
    pub const NOTE_CHARS: usize = 400;
    /// The client's or the server's build words in the hello and the welcome, characters.
    pub const CLIENT_CHARS: usize = 40;
    /// A player-list search, characters.
    pub const FIND_CHARS: usize = 32;
    /// A local operator's user name, characters.
    pub const USER_CHARS: usize = 32;
    /// An operator key's note (the keys file's NOTE), characters.
    pub const KEY_NOTE_CHARS: usize = 60;
    /// Rows in one answer of each kind (a request's `n` is 1 to the kind's cap). Each kind's largest page, every field
    /// at its maximum, fits [`MAX_FRAME`] (measured in `tests/admin_spec.rs`).
    pub const SESSIONS_PAGE: usize = 100;
    pub const PLAYERS_PAGE: usize = 100;
    pub const BANS_PAGE: usize = 40;
    pub const MUTES_PAGE: usize = 40;
    pub const AUDIT_PAGE: usize = 20;
    pub const REPORTS_PAGE: usize = 10;
    pub const CASES_PAGE: usize = 20;
    /// Operator keys a [`super::AdminDown::Keys`] lists (a keys file holds at most this many).
    pub const MAX_KEYS: usize = 100;
    /// The newest actions a [`super::PlayerDetail`] carries.
    pub const DETAIL_ACTIONS: usize = 20;
    /// The newest reports and audit lines a [`super::AdminDown::Case`] carries.
    pub const CASE_REPORTS: usize = 4;
    pub const CASE_HISTORY: usize = 10;
    /// Chat lines one report holds (the server's `report-lines` is at most this).
    pub const REPORT_LINES: usize = 20;
    /// Warnings in one [`super::Health`].
    pub const MAX_WARNINGS: usize = 16;
    /// The shortest timed mute or ban, seconds.
    pub const MIN_ACTION_SECS: u32 = 60;
    /// The longest timed mute, seconds (30 days).
    pub const MAX_MUTE_SECS: u32 = 30 * 86_400;
    /// The longest timed ban, seconds (one year); longer is permanent (`for_secs: None`).
    pub const MAX_BAN_SECS: u32 = 366 * 86_400;
    /// Admin sessions open at once (`admin-sessions`'s defaults).
    pub const LOCAL_SESSIONS: usize = 8;
    pub const REMOTE_SESSIONS: usize = 4;
    /// Requests per session: a burst, then this many a second.
    pub const REQUEST_BURST: u32 = 20;
    pub const REQUESTS_PER_SEC: u32 = 10;
    /// Moderation actions per operator: a burst, then this many a minute (`admin-actions-per-minute`).
    pub const ACTION_BURST: u32 = 10;
    pub const ACTIONS_PER_MINUTE: u32 = 10;
    /// Moderation actions on the whole server, an hour (`admin-actions-per-hour`).
    pub const ACTIONS_PER_HOUR: u32 = 120;
    /// Failed remote proofs from one address before it is locked out, and for how long.
    pub const PROOF_FAILURES: u32 = 3;
    pub const PROOF_LOCKOUT_SECS: u32 = 600;
    /// Failed remote proofs a minute, server-wide, before the admin ALPN closes, and for how long.
    pub const SERVER_PROOF_FAILURES: u32 = 20;
    pub const SERVER_LOCKOUT_SECS: u32 = 60;
    /// Live updates a session gets a second (more are coalesced; a full queue drops and counts).
    pub const EVENTS_PER_SEC: u32 = 2;
    /// How long a kicked key stays barred, seconds (as the ban file's `kick` lines).
    pub const KICK_BAR_SECS: u32 = 600;
}

use limits::*;

/// An operator's role (docs/developing/admin-protocol.md "Roles").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Role {
    /// Every read query and live updates.
    Watch,
    /// Watch, and kick, mute, unmute, ban up to [`MODERATOR_MAX_BAN_SECS`], unban, undo in the window, case notes.
    Moderate,
    /// Moderate, and permanent and longer bans, undo after the window, the keys list, the audit check. The server's own
    /// user or root on the local socket only.
    Owner,
}

/// What a moderation action is about. Its [`Category::kick_words`] are what a kicked player is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Category {
    Cheating,
    Abuse,
    Griefing,
    Spam,
    Name,
    Other,
}

/// Where a ban holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Scope {
    /// Rooms, games, the world and the Server Lobby (what `ban-file` does).
    Server,
    /// Chat only (what `chat-ban` does).
    Chat,
    /// The verified store's rankings (only on a server with a store).
    Rankings,
}

/// Who an action is aimed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    /// A player key, all 32 bytes.
    Key([u8; 32]),
    /// A connection without a proven key: its number and when it started (Unix ms), so a reused number is never hit.
    /// Kick and a mute for as long as it stays only; a ban needs a key.
    Conn { conn: u64, since_ms: u64 },
}

/// A session on the server.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SessionId {
    /// A game's own room (the host's code).
    Room(u32),
    /// A lobby game on the server.
    Game(u32),
    /// A shared-world instance.
    World(u16),
    /// The Server Lobby.
    Hub,
}

/// Why an action was taken: required on every action, undo and unban included.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reason {
    pub category: Category,
    /// [`REASON_MIN_CHARS`] to [`REASON_CHARS`] characters of [`admin_text_ok`] text, no space at either end.
    pub text: String,
}

/// A player-list filter.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerFilter {
    /// Only the players of this session.
    pub session: Option<SessionId>,
    /// Only names or fingerprints holding this text (1 to [`FIND_CHARS`] characters).
    pub text: Option<String>,
    /// Only players with a proven key.
    pub keyed_only: bool,
}

/// Bits of [`AdminUp::Subscribe`]: which live updates a session wants.
pub mod topics {
    pub const HEALTH: u8 = 1 << 0;
    pub const PLAYERS: u8 = 1 << 1;
    pub const SESSIONS: u8 = 1 << 2;
    pub const MODERATION: u8 = 1 << 3;
    pub const REPORTS: u8 = 1 << 4;
    pub const ALL: u8 = HEALTH | PLAYERS | SESSIONS | MODERATION | REPORTS;
}

/// Client to server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdminUp {
    /// The first message: the client's admin version and what it is ("studio 0.16.0", 1 to [`CLIENT_CHARS`]).
    Hello {
        version: u16,
        client: String,
    },
    /// Remote only, the answer to the welcome's challenge: the operator's public key and its signature over
    /// [`sign_in_message`].
    Prove {
        key: [u8; 32],
        sig: Signature,
    },
    /// The health numbers ([`AdminDown::Status`]).
    Status {
        id: u32,
    },
    /// The sessions, from the `from`-th, at most `n` ([`SESSIONS_PAGE`]).
    Sessions {
        id: u32,
        from: u32,
        n: u8,
    },
    /// The players on the server ([`PLAYERS_PAGE`]).
    Players {
        id: u32,
        from: u32,
        n: u8,
        filter: PlayerFilter,
    },
    /// One player in detail.
    Player {
        id: u32,
        target: Target,
    },
    /// The bans in force, of one scope or all ([`BANS_PAGE`]).
    Bans {
        id: u32,
        from: u32,
        n: u8,
        scope: Option<Scope>,
    },
    /// The mutes in force ([`MUTES_PAGE`]).
    Mutes {
        id: u32,
        from: u32,
        n: u8,
    },
    /// Audit lines, newest first, before `before_seq` (None: from the newest), of one key or all ([`AUDIT_PAGE`]).
    Audit {
        id: u32,
        before_seq: Option<u64>,
        n: u8,
        target: Option<[u8; 32]>,
    },
    /// The chat reports kept (only when the server takes reports; [`REPORTS_PAGE`]).
    Reports {
        id: u32,
        from: u32,
        n: u8,
    },
    /// The cases, open first ([`CASES_PAGE`]).
    Cases {
        id: u32,
        open_only: bool,
        from: u32,
        n: u8,
    },
    /// Live updates of these [`topics`] (0: none) as [`AdminDown::Event`]s.
    Subscribe {
        id: u32,
        topics: u8,
    },
    /// Takes the target off the server and bars its key for [`KICK_BAR_SECS`].
    Kick {
        id: u32,
        target: Target,
        reason: Reason,
    },
    /// Refuses the target's chat lines on the whole server for `for_secs` ([`MIN_ACTION_SECS`] to
    /// [`MAX_MUTE_SECS`]; a connection without a key: at most as long as it stays).
    Mute {
        id: u32,
        target: Target,
        for_secs: u32,
        reason: Reason,
    },
    Unmute {
        id: u32,
        target: Target,
        reason: Reason,
    },
    /// Bans a key in a scope for `for_secs` ([`MIN_ACTION_SECS`] to [`MAX_BAN_SECS`]; None: permanent, the owner's
    /// only; a moderator's at most [`MODERATOR_MAX_BAN_SECS`]).
    Ban {
        id: u32,
        target: Target,
        scope: Scope,
        for_secs: Option<u32>,
        reason: Reason,
    },
    Unban {
        id: u32,
        key: [u8; 32],
        scope: Scope,
        reason: Reason,
    },
    /// Reverses an action (its audit seq) exactly: within the undo window for a moderator, at any time for the owner.
    Undo {
        id: u32,
        action: u64,
        reason: Reason,
    },
    /// A note on a case (1 to [`NOTE_CHARS`]); `close` closes the case.
    CaseNote {
        id: u32,
        case: u32,
        text: String,
        close: bool,
    },
    /// The operator keys in force (owner).
    Keys {
        id: u32,
    },
    /// The session ends.
    Bye,
    /// Walks the audit log's hash chain (owner): answered [`AdminDown::AuditChecked`].
    AuditVerify {
        id: u32,
    },
    /// One case in detail: its reports, its history.
    Case {
        id: u32,
        case: u32,
    },
}

/// A file the operator writes by hand: the server never edits one, so an entry from it is lifted there.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileKind {
    /// `ban-file`.
    BanFile,
    /// `chat-ban-file`.
    ChatBanFile,
    /// `--ban` / `--chat-ban` on the command line or in the config (line 0: no line).
    CommandLine,
}

/// Which part of a request the server's checks refused ([`AdminRefusal::Invalid`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BadField {
    /// A mute's or ban's length is shorter than [`MIN_ACTION_SECS`] (a longer one is `TooLong`).
    Length,
    /// A page size of 0 or over the list's cap.
    Page,
    /// The reason is too short, too long or holds characters a reason may not.
    Reason,
    /// Another text: a find text, a case note, the client's name.
    Text,
    /// A subscription asks for a topic that does not exist.
    Topics,
}

/// Which rate limit refused a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Limit {
    /// The session's requests ([`REQUEST_BURST`], [`REQUESTS_PER_SEC`]).
    Requests,
    /// This operator's actions ([`ACTION_BURST`], [`ACTIONS_PER_MINUTE`]).
    OperatorActions,
    /// The server's actions ([`ACTIONS_PER_HOUR`]).
    ServerActions,
}

/// Why the server said no. A refusal of the hello or the proof ends the session; a refusal of a request does not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdminRefusal {
    /// The server speaks this admin version.
    Version {
        server: u16,
    },
    /// The session's role may not do this.
    NotAllowed,
    /// The proof does not verify, or the key is not in the keys file (or past its `until=`).
    BadProof,
    /// Too many failed proofs: try again in `secs`.
    LockedOut {
        secs: u32,
    },
    /// Over a rate limit: it frees up in `secs`. Never queued.
    RateLimited {
        limit: Limit,
        secs: u32,
    },
    /// No player, key, ban or mute of that target.
    NoSuchTarget,
    /// The connection the target named has left (or its number now belongs to another).
    TargetLeft,
    /// A ban needs a player with a proven key.
    NeedsKey,
    /// The server has no verified store (the Rankings scope).
    NoStore,
    /// The action's undo window is over (a moderator; the owner may still undo).
    UndoExpired,
    AlreadyUndone,
    /// Longer than this role may give: at most `max_secs` (0: no timed action of that length; permanent is the
    /// owner's).
    TooLong {
        max_secs: u32,
    },
    /// The entry is in a file the operator writes by hand: lift it there.
    InFile {
        file: FileKind,
        line: u32,
    },
    /// The server's admin sessions are all taken.
    Busy,
    /// A request before the session is open, a proof on the local socket, a second hello.
    OutOfOrder,
    /// No action of that seq in the audit log.
    NoSuchAction,
    /// No case of that number.
    NoSuchCase,
    /// The server takes no chat reports.
    NoReports,
    /// The action did not reach the audit log (the server wrote nothing and changed nothing): try again, tell the
    /// server's owner.
    AuditFailing,
    /// The request's values are out of range (the session stays open; nothing changed).
    Invalid {
        field: BadField,
    },
}

/// The server's warnings, as fixed codes (Studio words them).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HealthWarning {
    /// The hub's tick takes longer than its budget.
    TickOverBudget,
    /// The hub's event queue is near full.
    QueueNearFull,
    /// Writing the verified store fails.
    StoreWriteFailing,
    /// The ban file does not read (the last good list holds).
    BanFileUnreadable,
    /// The report sink drops reports.
    ReportSinkDropping,
    /// The admin keys file does not read (the last good list holds).
    AdminKeysUnreadable,
    /// Writing the audit log fails (actions are refused meanwhile).
    AuditWriteFailing,
    /// Writing the admin state file fails.
    StateWriteFailing,
}

/// The rendezvous registration's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rendezvous {
    /// The server registers with no rendezvous.
    Off,
    /// Registered.
    Up,
    /// Registration fails; retrying.
    Failing,
}

/// The verified store's numbers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoreHealth {
    pub players: u64,
    pub runs: u64,
    pub bytes: u64,
    pub verify_queue: u32,
    pub workers_busy: u16,
}

/// The report sink's counts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportSink {
    pub written: u64,
    pub dropped: u64,
}

/// The server's health.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Health {
    pub uptime_s: u64,
    /// The server's build words (at most [`CLIENT_CHARS`]).
    pub build: String,
    pub room_protocol: u16,
    pub players: u32,
    pub max_players: u32,
    pub connections: u32,
    pub rooms: u32,
    pub games: u32,
    pub world_instances: u32,
    pub world_players: u32,
    pub hub_players: u32,
    pub bytes_in_per_s: u64,
    pub bytes_out_per_s: u64,
    pub kicks_total: u64,
    pub refusals_last_min: u32,
    pub lockouts_now: u32,
    /// The hub's tick, microseconds, median and 99th percentile.
    pub hub_tick_us_p50: u32,
    pub hub_tick_us_p99: u32,
    pub event_queue: u32,
    pub rss_mib: u32,
    pub store: Option<StoreHealth>,
    pub rendezvous: Rendezvous,
    pub relay_channels: Option<u16>,
    pub report_sink: Option<ReportSink>,
    /// At most [`MAX_WARNINGS`], each code once.
    pub warnings: Vec<HealthWarning>,
}

/// What a session is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionState {
    Lobby,
    Countdown,
    Racing,
    Results,
    Roaming,
}

/// One session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRow {
    pub id: SessionId,
    /// The game's name (remote text, at most [`crate::limits::GAME_NAME_CHARS`]); empty for the world and the hub.
    pub name: String,
    pub players: u16,
    pub capacity: u16,
    pub state: SessionState,
    /// The race mode, as the room protocol's `RaceMode` index.
    pub mode: Option<u8>,
    pub track: Option<u32>,
    /// Seconds the session has run.
    pub age_s: u32,
}

/// One player on the server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerRow {
    pub conn: u64,
    /// When the connection started, Unix ms (with `conn`, the [`Target::Conn`]).
    pub since_ms: u64,
    /// The player's number in its session.
    pub number: u16,
    /// Remote text, at most [`crate::limits::NAME_CHARS`].
    pub name: String,
    pub key: Option<[u8; 32]>,
    /// The key's fingerprint (`0123-4567-89ab-cdef`), with the key.
    pub fp: Option<String>,
    pub session: Option<SessionId>,
    /// What the player is doing (the room protocol's [`crate::Activity`]).
    pub activity: crate::Activity,
    pub rtt_ms: u16,
    pub kbps_in: u32,
    /// The world's pose flags on this connection.
    pub flags: u16,
    /// The trust checks' strikes.
    pub strikes: u16,
    /// Muted until (Unix ms; [`FOREVER`]: until lifted or, without a key, while it stays).
    pub muted_until: Option<u64>,
}

/// One player in detail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlayerDetail {
    pub row: PlayerRow,
    pub car: u16,
    /// Reports kept on this key.
    pub reports: u16,
    /// The newest actions on this key (at most [`DETAIL_ACTIONS`]).
    pub actions: Vec<AuditRow>,
    pub case: Option<u32>,
}

/// Who took an action.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Actor {
    /// A local operator on the socket: its uid and user name (at most [`USER_CHARS`]).
    Local { uid: u32, user: String },
    /// A remote operator: its key and the keys file's note (at most [`KEY_NOTE_CHARS`]).
    Key { key: [u8; 32], note: String },
    /// The server itself (start, stop, expiry, a file reload).
    Server,
}

/// Where a ban or mute comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Source {
    /// An admin action.
    Admin { action: u64, by: Actor, reason: Reason, since_ms: u64 },
    /// A line of an operator's file, or the command line ([`FileKind::CommandLine`], line 0).
    File { file: FileKind, line: u32 },
}

/// One ban in force.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BanRow {
    pub key: Option<[u8; 32]>,
    /// The fingerprint: a file names keys by it, so a file's ban may have no full key.
    pub fp: String,
    pub scope: Scope,
    /// Until (Unix ms); None: permanent.
    pub until_ms: Option<u64>,
    pub source: Source,
}

/// One mute in force.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MuteRow {
    /// A key (or a fingerprint from a file), or a connection without a key.
    pub target: Option<Target>,
    pub fp: Option<String>,
    pub name: Option<String>,
    /// Until (Unix ms; [`FOREVER`]: until lifted).
    pub until_ms: u64,
    pub source: Source,
}

/// What an audit line records (its `act` word: [`Act::word`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Act {
    Start,
    Stop,
    SessionOpen,
    SessionClose,
    AuthFailed,
    KeyAdded,
    KeyRemoved,
    Kick,
    Mute,
    Unmute,
    Ban,
    Unban,
    Undo,
    Expire,
    CaseNote,
    CaseClose,
    StateRepair,
}

/// Who an audit line is about, as it was at the time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditTarget {
    pub who: Target,
    pub fp: Option<String>,
    pub name: Option<String>,
}

/// One audit line (the log's JSON line, without its hash).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditRow {
    pub seq: u64,
    /// Unix ms.
    pub time_ms: u64,
    pub actor: Actor,
    pub act: Act,
    pub target: Option<AuditTarget>,
    pub scope: Option<Scope>,
    pub for_secs: Option<u32>,
    pub reason: Option<Reason>,
    /// A case note's text (at most [`NOTE_CHARS`]).
    pub note: Option<String>,
    pub case: Option<u32>,
    /// The action this line undoes.
    pub undo_of: Option<u64>,
    /// Until when this action may be undone by a moderator (Unix ms).
    pub undo_until_ms: Option<u64>,
    /// Connections the action removed.
    pub affected: u16,
    /// The line that undid this action, if one has.
    pub undone_by: Option<u64>,
}

/// One line of a chat report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportLine {
    /// Seconds before the report.
    pub secs_before: u32,
    /// A chat line (the room protocol's chat text).
    pub text: String,
}

/// One chat report kept by the server (only when reports are on): the reported key and its last lines, never the
/// reporter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportRow {
    pub seq: u64,
    pub time_ms: u64,
    pub key: [u8; 32],
    pub fp: String,
    /// At most [`REPORT_LINES`].
    pub lines: Vec<ReportLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaseState {
    Open,
    Closed,
}

/// One case: the moderation story of one key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseRow {
    pub case: u32,
    pub key: [u8; 32],
    pub fp: String,
    /// The name last seen on the key (empty: never seen online).
    pub last_name: String,
    pub opened_ms: u64,
    pub updated_ms: u64,
    pub state: CaseState,
    pub reports: u16,
    pub actions: u16,
    pub last_action: Option<AuditRow>,
}

/// One operator key in force.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRow {
    pub key: [u8; 32],
    /// Watch or Moderate (owner is local only).
    pub role: Role,
    /// The last day it holds (`until=`), days since 1970-01-01.
    pub until_day: Option<u32>,
    pub note: String,
    pub last_used_ms: Option<u64>,
}

/// The audit chain's last check.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditCheck {
    /// Checked up to and with this seq.
    pub checked_to: u64,
    /// The first line whose hash does not follow, if any.
    pub broken_at: Option<u64>,
    pub when_ms: u64,
}

/// A live update.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdminEvent {
    Health(Health),
    /// A player came, or its row changed.
    Joined(PlayerRow),
    Left {
        conn: u64,
    },
    /// A session started or changed.
    Session(SessionRow),
    SessionEnded(SessionId),
    Action(AuditRow),
    Report(ReportRow),
    /// Updates this session missed (a slow reader): read the lists again.
    Missed(u32),
}

/// Server to client.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AdminDown {
    /// The answer to the hello. Local: `role` Some, `challenge` None. Remote: `challenge` Some (sign it), `role` None
    /// until [`AdminDown::SignedIn`].
    Welcome {
        version: u16,
        server_build: String,
        room_protocol: u16,
        /// The server's room-protocol feature bits.
        features: u32,
        role: Option<Role>,
        challenge: Option<[u8; 32]>,
        undo_secs: u32,
        /// The server's name (remote text, at most [`crate::limits::ROOM_CHARS`]; empty: none).
        server_name: String,
    },
    /// A request (its `id`), or the session (None), refused.
    Refused {
        id: Option<u32>,
        why: AdminRefusal,
    },
    Status {
        id: u32,
        health: Health,
    },
    Sessions {
        id: u32,
        total: u32,
        rows: Vec<SessionRow>,
    },
    Players {
        id: u32,
        total: u32,
        rows: Vec<PlayerRow>,
    },
    Player {
        id: u32,
        detail: PlayerDetail,
    },
    Bans {
        id: u32,
        total: u32,
        rows: Vec<BanRow>,
    },
    Mutes {
        id: u32,
        total: u32,
        rows: Vec<MuteRow>,
    },
    /// Audit lines, newest first; `head_seq` the newest line's; `checked` the chain's last check.
    Audit {
        id: u32,
        rows: Vec<AuditRow>,
        head_seq: u64,
        checked: Option<AuditCheck>,
    },
    Reports {
        id: u32,
        total: u32,
        rows: Vec<ReportRow>,
    },
    Cases {
        id: u32,
        total: u32,
        rows: Vec<CaseRow>,
    },
    Subscribed {
        id: u32,
        topics: u8,
    },
    /// An action is done: its audit seq, until when it may be undone (Unix ms), connections it removed.
    Done {
        id: u32,
        action: u64,
        undo_until_ms: u64,
        affected: u16,
    },
    Event(AdminEvent),
    Keys {
        id: u32,
        rows: Vec<KeyRow>,
    },
    /// Remote: the proof is accepted; the session's role.
    SignedIn {
        role: Role,
    },
    /// The answer to [`AdminUp::AuditVerify`].
    AuditChecked {
        id: u32,
        check: AuditCheck,
    },
    /// The answer to [`AdminUp::Case`]: the case, its newest reports ([`CASE_REPORTS`]) and audit lines
    /// ([`CASE_HISTORY`]).
    Case {
        id: u32,
        row: CaseRow,
        reports: Vec<ReportRow>,
        history: Vec<AuditRow>,
    },
}

// ---------------------------------------------------------------------------------------------------------------------
// Words: the audit log's JSON words and what people are shown.

impl Role {
    pub fn word(self) -> &'static str {
        match self {
            Role::Watch => "watch",
            Role::Moderate => "moderate",
            Role::Owner => "owner",
        }
    }

    pub fn from_word(w: &str) -> Option<Role> {
        [Role::Watch, Role::Moderate, Role::Owner].into_iter().find(|r| r.word() == w)
    }

    /// The longest timed ban this role may give, seconds.
    pub fn max_ban_secs(self) -> u32 {
        match self {
            Role::Watch => 0,
            Role::Moderate => MODERATOR_MAX_BAN_SECS,
            Role::Owner => MAX_BAN_SECS,
        }
    }
}

impl Category {
    pub const ALL: [Category; 6] =
        [Category::Cheating, Category::Abuse, Category::Griefing, Category::Spam, Category::Name, Category::Other];

    /// The audit log's word.
    pub fn word(self) -> &'static str {
        match self {
            Category::Cheating => "cheating",
            Category::Abuse => "abuse",
            Category::Griefing => "griefing",
            Category::Spam => "spam",
            Category::Name => "name",
            Category::Other => "other",
        }
    }

    pub fn from_word(w: &str) -> Option<Category> {
        Category::ALL.into_iter().find(|c| c.word() == w)
    }

    /// What a kicked player is told after "Removed by the server's operator: " ([`kick_text`]); never the moderator's
    /// own text.
    pub fn kick_words(self) -> &'static str {
        match self {
            Category::Cheating => "cheating",
            Category::Abuse => "abusive behaviour",
            Category::Griefing => "spoiling others' play",
            Category::Spam => "spam",
            Category::Name => "an unsuitable name",
            Category::Other => "a breach of the server's rules",
        }
    }

    /// The sentence a reason field starts with (editable), so an action needs no typing; it never repeats the category word, which is stored and shown beside it.
    pub fn default_reason(self) -> &'static str {
        match self {
            Category::Cheating => "an impossible result or a modified game",
            Category::Abuse => "insults or harassment of other players",
            Category::Griefing => "spoiling other players' races on purpose",
            Category::Spam => "flooding the chat or the server",
            Category::Name => "an offensive or misleading name",
            Category::Other => "against this server's rules",
        }
    }
}

/// The text a kicked player sees (the room protocol's `KickReason::Other`).
pub fn kick_text(c: Category) -> String {
    format!("Removed by the server's operator: {}.", c.kick_words())
}

impl Scope {
    pub fn word(self) -> &'static str {
        match self {
            Scope::Server => "server",
            Scope::Chat => "chat",
            Scope::Rankings => "rankings",
        }
    }

    pub fn from_word(w: &str) -> Option<Scope> {
        [Scope::Server, Scope::Chat, Scope::Rankings].into_iter().find(|s| s.word() == w)
    }
}

impl Act {
    pub const ALL: [Act; 17] = [
        Act::Start,
        Act::Stop,
        Act::SessionOpen,
        Act::SessionClose,
        Act::AuthFailed,
        Act::KeyAdded,
        Act::KeyRemoved,
        Act::Kick,
        Act::Mute,
        Act::Unmute,
        Act::Ban,
        Act::Unban,
        Act::Undo,
        Act::Expire,
        Act::CaseNote,
        Act::CaseClose,
        Act::StateRepair,
    ];

    /// The audit log's `act` word.
    pub fn word(self) -> &'static str {
        match self {
            Act::Start => "start",
            Act::Stop => "stop",
            Act::SessionOpen => "session-open",
            Act::SessionClose => "session-close",
            Act::AuthFailed => "auth-failed",
            Act::KeyAdded => "key-added",
            Act::KeyRemoved => "key-removed",
            Act::Kick => "kick",
            Act::Mute => "mute",
            Act::Unmute => "unmute",
            Act::Ban => "ban",
            Act::Unban => "unban",
            Act::Undo => "undo",
            Act::Expire => "expire",
            Act::CaseNote => "case-note",
            Act::CaseClose => "case-close",
            Act::StateRepair => "state-repair",
        }
    }

    pub fn from_word(w: &str) -> Option<Act> {
        Act::ALL.into_iter().find(|a| a.word() == w)
    }

    /// A moderation action (needs a reason, opens an undo window, counts against the action limits).
    pub fn is_action(self) -> bool {
        matches!(self, Act::Kick | Act::Mute | Act::Unmute | Act::Ban | Act::Unban | Act::Undo)
    }
}

impl AdminRefusal {
    /// The refusal in words for a person (the CLI's stderr, Studio's status line).
    pub fn words(&self) -> String {
        match self {
            AdminRefusal::Version { server } => version_words(*server),
            AdminRefusal::NotAllowed => "Your role on this server may not do that.".into(),
            AdminRefusal::BadProof => "The server does not accept this operator key.".into(),
            AdminRefusal::LockedOut { secs } => format!("Too many failed sign-ins: try again in {}.", span(*secs)),
            AdminRefusal::RateLimited { limit, secs } => {
                let what = match limit {
                    Limit::Requests => "Too many requests",
                    Limit::OperatorActions => "Too many actions from you",
                    Limit::ServerActions => "Too many actions on this server this hour",
                };
                format!("{what}: try again in {}.", span(*secs))
            }
            AdminRefusal::NoSuchTarget => "No such player, ban or mute.".into(),
            AdminRefusal::TargetLeft => "That player has left.".into(),
            AdminRefusal::NeedsKey => "That player has no key: kick or mute them; a ban needs a key.".into(),
            AdminRefusal::NoStore => "This server keeps no rankings.".into(),
            AdminRefusal::UndoExpired => "The undo window is over: use unban or unmute.".into(),
            AdminRefusal::AlreadyUndone => "That action was undone already.".into(),
            AdminRefusal::TooLong { max_secs: 0 } => "Only the server's owner may give that.".into(),
            AdminRefusal::TooLong { max_secs } => format!("Your role may give at most {}.", span(*max_secs)),
            AdminRefusal::InFile { file: FileKind::CommandLine, .. } => {
                "This entry is on the server's command line or in its config: remove it there.".into()
            }
            AdminRefusal::InFile { file, line } => {
                let f = if *file == FileKind::BanFile { "ban file" } else { "chat ban file" };
                format!("This entry is in your {f}, line {line}; remove it there.")
            }
            AdminRefusal::Busy => "The server's admin sessions are all taken: try again later.".into(),
            AdminRefusal::OutOfOrder => "The server did not expect that message now.".into(),
            AdminRefusal::NoSuchAction => "No action of that number in the audit log.".into(),
            AdminRefusal::NoSuchCase => "No case of that number.".into(),
            AdminRefusal::NoReports => "This server takes no chat reports.".into(),
            AdminRefusal::AuditFailing => {
                "The server could not write its audit log, so it changed nothing: tell the server's owner.".into()
            }
            AdminRefusal::Invalid { field } => match field {
                BadField::Length => format!("That length is too short: at least {}.", span(MIN_ACTION_SECS)),
                BadField::Page => "That page size is not allowed (1 up to the list's cap).".into(),
                BadField::Reason => format!(
                    "The reason must be {REASON_MIN_CHARS} to {REASON_CHARS} characters of plain text."
                ),
                BadField::Text => "That text is empty, too long or holds characters that are not allowed.".into(),
                BadField::Topics => "That subscription names a topic that does not exist.".into(),
            },
        }
    }
}

fn span(secs: u32) -> String {
    match secs {
        s if s >= 2 * 86_400 && s % 86_400 == 0 => format!("{} days", s / 86_400),
        s if s >= 7200 && s % 3600 == 0 => format!("{} hours", s / 3600),
        s if s >= 120 => format!("{} minutes", s.div_ceil(60)),
        1 => "1 second".into(),
        s => format!("{s} seconds"),
    }
}

/// The words of a version refusal, from the client's side: the server speaks `server`.
pub fn version_words(server: u16) -> String {
    let ours = ADMIN_VERSION;
    match server.cmp(&ours) {
        std::cmp::Ordering::Greater => format!(
            "This program is older than the server (admin version {ours} here, {server} there): update Overbright."
        ),
        std::cmp::Ordering::Less => format!(
            "The server is older than this program (admin version {server} there, {ours} here): update the server's ob-server."
        ),
        std::cmp::Ordering::Equal => format!("The server speaks the same admin version ({ours})."),
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// Text rules.

/// Whether `c` may stand in admin text (reasons, notes, user names, key notes, a search): any character but a control
/// character, a bidirectional override or isolate, a line or paragraph separator, or a byte-order mark: nothing that
/// could break a log line or make a terminal or a list show text other than it holds.
pub fn admin_glyph(c: char) -> bool {
    !(c.is_control()
        || matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        || matches!(c, '\u{2028}' | '\u{2029}' | '\u{FEFF}'))
}

/// Admin text: `min` to `max` characters, each an [`admin_glyph`], no space at either end.
pub fn admin_text_ok(s: &str, min: usize, max: usize) -> Result<(), &'static str> {
    if s.len() > max * 4 {
        return Err("text length");
    }
    let n = s.chars().count();
    if n < min || n > max {
        return Err("text length");
    }
    if !s.chars().all(admin_glyph) {
        return Err("character admin text may not hold");
    }
    if s.trim() != s {
        return Err("space at the end of admin text");
    }
    Ok(())
}

/// Admin text as the protocol takes it: characters that are not [`admin_glyph`]s dropped (a tab or a line break
/// becomes a space), runs of spaces made one, no space at either end, cut to `max` characters. A sender cleans with
/// this; a receiver refuses what is not clean.
pub fn admin_text_clean(s: &str, max: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    let mut space = false;
    for c in s.chars() {
        let c = if c.is_whitespace() { ' ' } else { c };
        if !admin_glyph(c) {
            continue;
        }
        if c == ' ' {
            space = !out.is_empty();
            continue;
        }
        if space {
            if n + 2 > max {
                break;
            }
            out.push(' ');
            n += 1;
            space = false;
        }
        if n + 1 > max {
            break;
        }
        out.push(c);
        n += 1;
    }
    out
}

impl Reason {
    /// A reason from what a person typed: cleaned ([`admin_text_clean`]), then checked. Err: too short (fewer than
    /// [`REASON_MIN_CHARS`] characters are left).
    pub fn new(category: Category, text: &str) -> Result<Reason, &'static str> {
        let r = Reason { category, text: admin_text_clean(text, REASON_CHARS) };
        r.validate()?;
        Ok(r)
    }

    /// The category's default sentence ([`Category::default_reason`]).
    pub fn default_for(category: Category) -> Reason {
        Reason { category, text: category.default_reason().into() }
    }
}

/// True for a fingerprint as the logs write it: four groups of four lowercase hex digits (`0123-4567-89ab-cdef`).
pub fn fingerprint_ok(fp: &str) -> bool {
    fp.len() == 19
        && fp.split('-').count() == 4
        && fp.split('-').all(|g| g.len() == 4 && g.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

// ---------------------------------------------------------------------------------------------------------------------
// Signed bytes, framing.

/// The bytes a remote operator signs: [`SIGN_IN_DOMAIN`], the 32 bytes of the TLS exporter ([`SIGN_IN_EXPORT_LABEL`],
/// empty context), the SHA-256 of the server's certificate, the welcome's nonce and the operator's public key.
pub fn sign_in_message(export: &[u8; 32], server_cert_hash: &[u8; 32], nonce: &[u8; 32], key: &[u8; 32]) -> Vec<u8> {
    let mut m = Vec::with_capacity(SIGN_IN_DOMAIN.len() + 128);
    m.extend_from_slice(SIGN_IN_DOMAIN);
    m.extend_from_slice(export);
    m.extend_from_slice(server_cert_hash);
    m.extend_from_slice(nonce);
    m.extend_from_slice(key);
    m
}

/// Decodes a client's message (a frame's payload) of at most `cap` bytes: [`PRE_AUTH_FRAME`] before a remote proof,
/// [`MAX_FRAME`] after.
pub fn decode_up(bytes: &[u8], cap: usize) -> Result<AdminUp, DecodeError> {
    decode_capped(bytes, cap.min(MAX_FRAME))
}

/// What the server does with a frame from an open session ([`decode_up_open`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpFrame {
    /// A valid request.
    Msg(AdminUp),
    /// A request whose values are out of range: answer `Refused { id, why }` and keep the session. (Not for a frame
    /// that is not a message at all: that ends the session.)
    Refuse { id: Option<u32>, why: AdminRefusal },
}

/// Decodes a message of an open session. Like [`decode_up`], but a message that decodes and only fails
/// [`Validate`] (a mute of 40 days, a page of 0) comes back as the refusal to answer it with, with the request's `id`.
/// A frame that is too long, malformed or followed by more bytes is still an error.
pub fn decode_up_open(bytes: &[u8], cap: usize) -> Result<UpFrame, DecodeError> {
    match decode_capped::<AdminUp>(bytes, cap.min(MAX_FRAME)) {
        Ok(m) => Ok(UpFrame::Msg(m)),
        Err(DecodeError::Invalid(_)) => {
            let (m, _) = postcard::take_from_bytes::<AdminUp>(bytes).map_err(|_| DecodeError::Malformed)?;
            Ok(UpFrame::Refuse { id: up_id(&m), why: invalid_refusal(&m) })
        }
        Err(e) => Err(e),
    }
}

/// The id a request carries (None: `Hello`, `Prove`, `Bye`).
pub fn up_id(req: &AdminUp) -> Option<u32> {
    use AdminUp::*;
    match req {
        Hello { .. } | Prove { .. } | Bye => None,
        Status { id } | Sessions { id, .. } | Players { id, .. } | Player { id, .. } | Bans { id, .. } => Some(*id),
        Mutes { id, .. } | Audit { id, .. } | Reports { id, .. } | Cases { id, .. } | Subscribe { id, .. } => Some(*id),
        Kick { id, .. } | Mute { id, .. } | Unmute { id, .. } | Ban { id, .. } | Unban { id, .. } => Some(*id),
        Undo { id, .. } | CaseNote { id, .. } | Keys { id } | AuditVerify { id } | Case { id, .. } => Some(*id),
    }
}

/// The refusal for a request that fails [`Validate`]: a length over the limit is `TooLong` (the longest allowed),
/// anything else `Invalid` with the part that failed. Meant for requests that did fail; any other gets `Invalid`
/// with the text field.
pub fn invalid_refusal(req: &AdminUp) -> AdminRefusal {
    let bad = |field| AdminRefusal::Invalid { field };
    match req {
        AdminUp::Mute { for_secs, .. } if *for_secs > MAX_MUTE_SECS => AdminRefusal::TooLong { max_secs: MAX_MUTE_SECS },
        AdminUp::Ban { for_secs: Some(s), .. } if *s > MAX_BAN_SECS => AdminRefusal::TooLong { max_secs: MAX_BAN_SECS },
        AdminUp::Mute { for_secs, .. } if *for_secs < MIN_ACTION_SECS => bad(BadField::Length),
        AdminUp::Ban { for_secs: Some(s), .. } if *s < MIN_ACTION_SECS => bad(BadField::Length),
        AdminUp::Mute { .. }
        | AdminUp::Ban { .. }
        | AdminUp::Kick { .. }
        | AdminUp::Unmute { .. }
        | AdminUp::Unban { .. }
        | AdminUp::Undo { .. } => bad(BadField::Reason),
        AdminUp::Sessions { n, .. } if page(*n, SESSIONS_PAGE).is_err() => bad(BadField::Page),
        AdminUp::Players { n, .. } if page(*n, PLAYERS_PAGE).is_err() => bad(BadField::Page),
        AdminUp::Bans { n, .. } if page(*n, BANS_PAGE).is_err() => bad(BadField::Page),
        AdminUp::Mutes { n, .. } if page(*n, MUTES_PAGE).is_err() => bad(BadField::Page),
        AdminUp::Audit { n, .. } if page(*n, AUDIT_PAGE).is_err() => bad(BadField::Page),
        AdminUp::Reports { n, .. } if page(*n, REPORTS_PAGE).is_err() => bad(BadField::Page),
        AdminUp::Cases { n, .. } if page(*n, CASES_PAGE).is_err() => bad(BadField::Page),
        AdminUp::Subscribe { .. } => bad(BadField::Topics),
        _ => bad(BadField::Text),
    }
}

/// Decodes a server's message (at most [`MAX_FRAME`] bytes).
pub fn decode_down(bytes: &[u8]) -> Result<AdminDown, DecodeError> {
    decode_capped(bytes, MAX_FRAME)
}

/// Encodes a message as a frame (at most [`MAX_FRAME`] bytes of payload).
pub fn encode<T: Serialize>(msg: &T) -> Result<Vec<u8>, DecodeError> {
    encode_frame_capped(msg, MAX_FRAME)
}

/// A frame reader for the admin stream, starting at `cap` ([`PRE_AUTH_FRAME`] on a remote server until the proof,
/// then [`FrameReader::set_cap`] to [`MAX_FRAME`]; [`MAX_FRAME`] on the local socket and on the client).
pub fn frame_reader(cap: usize) -> FrameReader {
    FrameReader::with_cap(cap.min(MAX_FRAME))
}

// ---------------------------------------------------------------------------------------------------------------------
// Validation.

fn page(n: u8, cap: usize) -> Result<(), &'static str> {
    if n == 0 || usize::from(n) > cap {
        return Err("page size");
    }
    Ok(())
}

fn rows<T>(v: &[T], cap: usize, each: impl Fn(&T) -> Result<(), &'static str>) -> Result<(), &'static str> {
    if v.len() > cap {
        return Err("too many rows");
    }
    v.iter().try_for_each(each)
}

fn fp_ok(fp: &str) -> Result<(), &'static str> {
    if fingerprint_ok(fp) { Ok(()) } else { Err("fingerprint") }
}

fn opt<T>(v: &Option<T>, f: impl Fn(&T) -> Result<(), &'static str>) -> Result<(), &'static str> {
    v.as_ref().map_or(Ok(()), f)
}

fn player_name(s: &str) -> Result<(), &'static str> {
    crate::validate::name_ok(s, crate::limits::NAME_CHARS)
}

impl Validate for Reason {
    fn validate(&self) -> Result<(), &'static str> {
        admin_text_ok(&self.text, REASON_MIN_CHARS, REASON_CHARS)
    }
}

impl Validate for PlayerFilter {
    fn validate(&self) -> Result<(), &'static str> {
        opt(&self.text, |t| admin_text_ok(t, 1, FIND_CHARS))
    }
}

impl Validate for AdminUp {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            AdminUp::Hello { client, .. } => admin_text_ok(client, 1, CLIENT_CHARS),
            AdminUp::Prove { .. } | AdminUp::Status { .. } | AdminUp::Player { .. } | AdminUp::Keys { .. } => Ok(()),
            AdminUp::Bye | AdminUp::AuditVerify { .. } | AdminUp::Case { .. } => Ok(()),
            AdminUp::Sessions { n, .. } => page(*n, SESSIONS_PAGE),
            AdminUp::Players { n, filter, .. } => {
                page(*n, PLAYERS_PAGE)?;
                filter.validate()
            }
            AdminUp::Bans { n, .. } => page(*n, BANS_PAGE),
            AdminUp::Mutes { n, .. } => page(*n, MUTES_PAGE),
            AdminUp::Audit { n, .. } => page(*n, AUDIT_PAGE),
            AdminUp::Reports { n, .. } => page(*n, REPORTS_PAGE),
            AdminUp::Cases { n, .. } => page(*n, CASES_PAGE),
            AdminUp::Subscribe { topics, .. } if topics & !topics::ALL != 0 => Err("topics"),
            AdminUp::Subscribe { .. } => Ok(()),
            AdminUp::Kick { reason, .. } | AdminUp::Unmute { reason, .. } => reason.validate(),
            AdminUp::Unban { reason, .. } | AdminUp::Undo { reason, .. } => reason.validate(),
            AdminUp::Mute { for_secs, reason, .. } => {
                if !(MIN_ACTION_SECS..=MAX_MUTE_SECS).contains(for_secs) {
                    return Err("mute length");
                }
                reason.validate()
            }
            AdminUp::Ban { for_secs, reason, .. } => {
                if for_secs.is_some_and(|s| !(MIN_ACTION_SECS..=MAX_BAN_SECS).contains(&s)) {
                    return Err("ban length");
                }
                reason.validate()
            }
            AdminUp::CaseNote { text, .. } => admin_text_ok(text, 1, NOTE_CHARS),
        }
    }
}

impl Validate for AdminRefusal {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            AdminRefusal::InFile { file: FileKind::CommandLine, line: 0 } => Ok(()),
            AdminRefusal::InFile { file: FileKind::CommandLine, .. } => Err("command line has no line"),
            AdminRefusal::InFile { line: 0, .. } => Err("file line"),
            _ => Ok(()),
        }
    }
}

impl Validate for Health {
    fn validate(&self) -> Result<(), &'static str> {
        admin_text_ok(&self.build, 1, CLIENT_CHARS)?;
        if self.warnings.len() > MAX_WARNINGS {
            return Err("too many warnings");
        }
        for (i, w) in self.warnings.iter().enumerate() {
            if self.warnings[..i].contains(w) {
                return Err("a warning twice");
            }
        }
        Ok(())
    }
}

impl Validate for SessionRow {
    fn validate(&self) -> Result<(), &'static str> {
        if !self.name.is_empty() {
            crate::validate::name_ok(&self.name, crate::limits::GAME_NAME_CHARS)?;
        }
        if self.players > self.capacity && self.capacity != 0 {
            return Err("players over capacity");
        }
        Ok(())
    }
}

impl Validate for PlayerRow {
    fn validate(&self) -> Result<(), &'static str> {
        player_name(&self.name)?;
        if self.key.is_some() != self.fp.is_some() {
            return Err("key without fingerprint");
        }
        opt(&self.fp, |f| fp_ok(f))
    }
}

impl Validate for Actor {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            Actor::Local { user, .. } => admin_text_ok(user, 1, USER_CHARS),
            Actor::Key { note, .. } => admin_text_ok(note, 0, KEY_NOTE_CHARS),
            Actor::Server => Ok(()),
        }
    }
}

impl Validate for Source {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            Source::Admin { by, reason, .. } => {
                by.validate()?;
                reason.validate()
            }
            Source::File { file, line } => AdminRefusal::InFile { file: *file, line: *line }.validate(),
        }
    }
}

impl Validate for BanRow {
    fn validate(&self) -> Result<(), &'static str> {
        fp_ok(&self.fp)?;
        self.source.validate()
    }
}

impl Validate for MuteRow {
    fn validate(&self) -> Result<(), &'static str> {
        opt(&self.fp, |f| fp_ok(f))?;
        opt(&self.name, |n| player_name(n))?;
        if self.target.is_none() && self.fp.is_none() {
            return Err("mute of nobody");
        }
        self.source.validate()
    }
}

impl Validate for AuditRow {
    fn validate(&self) -> Result<(), &'static str> {
        self.actor.validate()?;
        opt(&self.target, |t| {
            opt(&t.fp, |f| fp_ok(f))?;
            opt(&t.name, |n| player_name(n))
        })?;
        opt(&self.reason, |r| r.validate())?;
        opt(&self.note, |n| admin_text_ok(n, 1, NOTE_CHARS))?;
        if self.act.is_action() && self.reason.is_none() {
            return Err("an action without a reason");
        }
        Ok(())
    }
}

impl Validate for ReportRow {
    fn validate(&self) -> Result<(), &'static str> {
        fp_ok(&self.fp)?;
        rows(&self.lines, REPORT_LINES, |l| crate::validate::chat_text_ok(&l.text))
    }
}

impl Validate for CaseRow {
    fn validate(&self) -> Result<(), &'static str> {
        fp_ok(&self.fp)?;
        if !self.last_name.is_empty() {
            player_name(&self.last_name)?;
        }
        opt(&self.last_action, |a| a.validate())
    }
}

impl Validate for KeyRow {
    fn validate(&self) -> Result<(), &'static str> {
        if self.role == Role::Owner {
            return Err("an owner key");
        }
        admin_text_ok(&self.note, 0, KEY_NOTE_CHARS)
    }
}

impl Validate for AdminEvent {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            AdminEvent::Health(h) => h.validate(),
            AdminEvent::Joined(p) => p.validate(),
            AdminEvent::Session(s) => s.validate(),
            AdminEvent::Action(a) => a.validate(),
            AdminEvent::Report(r) => r.validate(),
            AdminEvent::Left { .. } | AdminEvent::SessionEnded(_) | AdminEvent::Missed(_) => Ok(()),
        }
    }
}

impl Validate for AdminDown {
    fn validate(&self) -> Result<(), &'static str> {
        match self {
            AdminDown::Welcome { server_build, role, challenge, server_name, .. } => {
                admin_text_ok(server_build, 1, CLIENT_CHARS)?;
                if role.is_some() == challenge.is_some() {
                    return Err("a welcome has a role or a challenge");
                }
                remote_text_ok(server_name, crate::limits::ROOM_CHARS, true)?;
                if server_name.trim() != server_name {
                    return Err("space at the end of a name");
                }
                Ok(())
            }
            AdminDown::Refused { why, .. } => why.validate(),
            AdminDown::Status { health, .. } => health.validate(),
            AdminDown::Sessions { rows: r, .. } => rows(r, SESSIONS_PAGE, Validate::validate),
            AdminDown::Players { rows: r, .. } => rows(r, PLAYERS_PAGE, Validate::validate),
            AdminDown::Player { detail, .. } => {
                detail.row.validate()?;
                rows(&detail.actions, DETAIL_ACTIONS, Validate::validate)
            }
            AdminDown::Bans { rows: r, .. } => rows(r, BANS_PAGE, Validate::validate),
            AdminDown::Mutes { rows: r, .. } => rows(r, MUTES_PAGE, Validate::validate),
            AdminDown::Audit { rows: r, .. } => rows(r, AUDIT_PAGE, Validate::validate),
            AdminDown::Reports { rows: r, .. } => rows(r, REPORTS_PAGE, Validate::validate),
            AdminDown::Cases { rows: r, .. } => rows(r, CASES_PAGE, Validate::validate),
            AdminDown::Subscribed { topics, .. } if topics & !topics::ALL != 0 => Err("topics"),
            AdminDown::Subscribed { .. } | AdminDown::Done { .. } | AdminDown::SignedIn { .. } => Ok(()),
            AdminDown::AuditChecked { .. } => Ok(()),
            AdminDown::Event(e) => e.validate(),
            AdminDown::Keys { rows: r, .. } => rows(r, MAX_KEYS, Validate::validate),
            AdminDown::Case { row, reports, history, .. } => {
                row.validate()?;
                rows(reports, CASE_REPORTS, Validate::validate)?;
                rows(history, CASE_HISTORY, Validate::validate)
            }
        }
    }
}
