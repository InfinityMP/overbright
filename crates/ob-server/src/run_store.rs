//! The verified-play server's store (SQLite, one file the operator names): players, runs and results.
//!
//! - A player is a public key and the display name it last signed in with, with the first and last day it was seen.
//!   No address, no e-mail, nothing else about the person.
//! - A run is kept once, by the SHA-256 of its bytes (a run file: the player's own recording of inputs and poses; no
//!   game file). Each player who submitted those bytes has a submission row with their signature over them and its
//!   time, so a board can credit the first one.
//! - A result is what the verify worker (#728) found for a run; this store only keeps it.
//! - An attempt (#733) is a token the server gave one key for one trial, with its end; the run submitted with it, the
//!   SHA-256 of that run's inputs and the submission's order. A board is read from the attempts and their results:
//!   each key's best verified time of the trial. A ghost is a verified run's positions without its inputs.
//! - The daily run's seed is kept here (`meta`), made once.
//! - Caps ([`StoreLimits`]): players in all, runs per player, bytes in all. A full store refuses; it never drops data
//!   by itself (retention and the export/delete commands are the operator kit's, #735).
//!
//! The file is made readable by its owner only on Unix (0600), and SQLite's `secure_delete` overwrites what is
//! deleted.

use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;

/// The caps of a store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StoreLimits {
    /// Players (keys) in all.
    pub max_players: u64,
    /// Runs one key may have submitted.
    pub max_runs_per_player: u64,
    /// Bytes of run files in all.
    pub max_total_bytes: u64,
}

impl Default for StoreLimits {
    fn default() -> Self {
        Self { max_players: 100_000, max_runs_per_player: 1_000, max_total_bytes: 4 * 1024 * 1024 * 1024 }
    }
}

/// Why the store said no.
#[derive(Debug)]
pub enum StoreError {
    /// A cap of [`StoreLimits`] is reached.
    Full,
    /// SQLite failed (the file, the disk).
    Db(rusqlite::Error),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::Full => write!(f, "the store is full"),
            StoreError::Db(e) => write!(f, "store: {e}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(e: rusqlite::Error) -> Self {
        StoreError::Db(e)
    }
}

/// An attempt token as the store keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attempt {
    pub player: [u8; 32],
    pub trial: String,
    pub expires: i64,
    /// The run submitted with it (None: unused).
    pub run: Option<[u8; 32]>,
}

/// A row of a board as the store reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoardEntry {
    /// 1-based; equal times share a place.
    pub place: u32,
    pub player: [u8; 32],
    pub name: String,
    pub ms: u64,
    pub run: [u8; 32],
    /// The run's inputs came live and kept pace with the server's clock (#732).
    pub witnessed: bool,
}

/// Why an attempt's run was not taken.
#[derive(Debug)]
pub enum AttemptError {
    /// No such token, or another key's.
    Unknown,
    Used,
    Expired,
    Store(StoreError),
}

impl From<StoreError> for AttemptError {
    fn from(e: StoreError) -> Self {
        AttemptError::Store(e)
    }
}

impl From<rusqlite::Error> for AttemptError {
    fn from(e: rusqlite::Error) -> Self {
        AttemptError::Store(StoreError::Db(e))
    }
}

fn key32(v: Vec<u8>) -> [u8; 32] {
    v.as_slice().try_into().unwrap_or([0; 32])
}

/// What the verify worker found for a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunResult {
    /// Whether the run re-simulated to the end it claims.
    pub verified: bool,
    /// The finish time in milliseconds, or the score, as the run's mode counts it.
    pub value: Option<u64>,
    /// The re-simulation's root hash.
    pub root_hash: [u8; 32],
    /// Plain words for a refusal (empty when verified).
    pub note: String,
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS players (
    key        BLOB PRIMARY KEY CHECK (length(key) = 32),
    name       TEXT NOT NULL,
    first_seen INTEGER NOT NULL,
    last_seen  INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS runs (
    hash     BLOB PRIMARY KEY CHECK (length(hash) = 32),
    size     INTEGER NOT NULL,
    body     BLOB NOT NULL,
    received INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS submissions (
    run    BLOB NOT NULL REFERENCES runs(hash) ON DELETE CASCADE,
    player BLOB NOT NULL REFERENCES players(key) ON DELETE CASCADE,
    sig    BLOB NOT NULL CHECK (length(sig) = 64),
    at     INTEGER NOT NULL,
    seq    INTEGER NOT NULL,
    PRIMARY KEY (run, player)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS submissions_player ON submissions(player);
CREATE INDEX IF NOT EXISTS submissions_seq ON submissions(seq);
CREATE TABLE IF NOT EXISTS meta (
    key   TEXT PRIMARY KEY,
    value BLOB NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS attempts (
    token   BLOB PRIMARY KEY CHECK (length(token) = 32),
    player  BLOB NOT NULL REFERENCES players(key) ON DELETE CASCADE,
    trial   TEXT NOT NULL,
    issued  INTEGER NOT NULL,
    expires INTEGER NOT NULL,
    run     BLOB UNIQUE REFERENCES runs(hash) ON DELETE SET NULL,
    inputs  BLOB,
    seq     INTEGER,
    witnessed INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS attempts_player ON attempts(player);
CREATE INDEX IF NOT EXISTS attempts_trial ON attempts(trial);
CREATE INDEX IF NOT EXISTS attempts_inputs ON attempts(inputs);
CREATE TABLE IF NOT EXISTS ghosts (
    run  BLOB PRIMARY KEY REFERENCES runs(hash) ON DELETE CASCADE,
    body BLOB NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS banned (
    key  BLOB PRIMARY KEY CHECK (length(key) = 32),
    at   INTEGER NOT NULL,
    note TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS results (
    run       BLOB PRIMARY KEY REFERENCES runs(hash) ON DELETE CASCADE,
    verified  INTEGER NOT NULL,
    value     INTEGER,
    root_hash BLOB NOT NULL CHECK (length(root_hash) = 32),
    note      TEXT NOT NULL,
    at        INTEGER NOT NULL
) WITHOUT ROWID;
";

/// One line of the operator's player list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerRow {
    pub key: [u8; 32],
    pub name: String,
    pub first_seen: i64,
    pub last_seen: i64,
    pub runs: u64,
    pub banned: bool,
}

/// What a delete or the retention timers removed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Deleted {
    pub players: u64,
    pub runs: u64,
}

/// The store.
pub struct RunStore {
    db: Connection,
    limits: StoreLimits,
}

impl RunStore {
    /// The store in the file at `path`, made if missing (0600 on Unix).
    pub fn open(path: &Path, limits: StoreLimits) -> Result<Self, StoreError> {
        #[cfg(unix)]
        if !path.exists() {
            use std::os::unix::fs::OpenOptionsExt;
            // Made empty here so SQLite opens a file only its owner can read (it would follow the umask).
            let _ = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
        }
        Self::init(Connection::open(path)?, limits)
    }

    /// A store in memory (tests).
    pub fn in_memory(limits: StoreLimits) -> Result<Self, StoreError> {
        Self::init(Connection::open_in_memory()?, limits)
    }

    fn init(db: Connection, limits: StoreLimits) -> Result<Self, StoreError> {
        db.pragma_update(None, "foreign_keys", true)?;
        db.pragma_update(None, "secure_delete", true)?;
        // WAL where the file system has it (an in-memory store answers "memory").
        let _: String = db.query_row("PRAGMA journal_mode = WAL", [], |r| r.get(0))?;
        // With WAL, NORMAL keeps the file consistent after a crash (a last commit may be lost) and syncs far less.
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.execute_batch(SCHEMA)?;
        // Version 3 (#732): an attempt's run may be witnessed. A store made before has the column added.
        let has: bool = db
            .prepare("SELECT 1 FROM pragma_table_info('attempts') WHERE name = 'witnessed'")?
            .exists([])?;
        if !has {
            db.execute_batch("ALTER TABLE attempts ADD COLUMN witnessed INTEGER NOT NULL DEFAULT 0")?;
        }
        db.pragma_update(None, "user_version", 3)?;
        Ok(Self { db, limits })
    }

    /// Records a sign-in of `key` as `name` at `now` (Unix seconds). Ok(true): a new player.
    pub fn sign_in(&mut self, key: &[u8; 32], name: &str, now: i64) -> Result<bool, StoreError> {
        let n = self
            .db
            .execute("UPDATE players SET name = ?2, last_seen = ?3 WHERE key = ?1", params![&key[..], name, now])?;
        if n > 0 {
            return Ok(false);
        }
        if self.players()? >= self.limits.max_players {
            return Err(StoreError::Full);
        }
        self.db.execute(
            "INSERT INTO players (key, name, first_seen, last_seen) VALUES (?1, ?2, ?3, ?3)",
            params![&key[..], name, now],
        )?;
        Ok(true)
    }

    /// Whether `key` may submit one more run (its runs below the cap).
    pub fn may_submit(&self, key: &[u8; 32]) -> Result<bool, StoreError> {
        let n: u64 =
            self.db.query_row("SELECT count(*) FROM submissions WHERE player = ?1", [&key[..]], |r| r.get(0))?;
        Ok(n < self.limits.max_runs_per_player)
    }

    /// Stores a run submitted by `key` (signed in before) with its signature. Ok(true): these bytes are new to the
    /// store (false: kept once already, only the submission is added if it is this player's first).
    pub fn put_run(
        &mut self,
        key: &[u8; 32],
        hash: &[u8; 32],
        sig: &[u8; 64],
        body: &[u8],
        now: i64,
    ) -> Result<bool, StoreError> {
        let tx = self.db.transaction()?;
        let new = Self::put_run_tx(&tx, &self.limits, key, hash, sig, body, now)?;
        tx.commit()?;
        Ok(new)
    }

    fn put_run_tx(
        tx: &rusqlite::Transaction,
        limits: &StoreLimits,
        key: &[u8; 32],
        hash: &[u8; 32],
        sig: &[u8; 64],
        body: &[u8],
        now: i64,
    ) -> Result<bool, StoreError> {
        let have: bool =
            tx.query_row("SELECT 1 FROM runs WHERE hash = ?1", [&hash[..]], |_| Ok(())).optional()?.is_some();
        let mine: bool = tx
            .query_row("SELECT 1 FROM submissions WHERE run = ?1 AND player = ?2", [&hash[..], &key[..]], |_| Ok(()))
            .optional()?
            .is_some();
        if !mine {
            let n: u64 =
                tx.query_row("SELECT count(*) FROM submissions WHERE player = ?1", [&key[..]], |r| r.get(0))?;
            if n >= limits.max_runs_per_player {
                return Err(StoreError::Full);
            }
        }
        if !have {
            let total: u64 = tx.query_row("SELECT coalesce(sum(size), 0) FROM runs", [], |r| r.get(0))?;
            if total + body.len() as u64 > limits.max_total_bytes {
                return Err(StoreError::Full);
            }
            tx.execute(
                "INSERT INTO runs (hash, size, body, received) VALUES (?1, ?2, ?3, ?4)",
                params![&hash[..], body.len() as i64, body, now],
            )?;
        }
        if !mine {
            tx.execute(
                "INSERT INTO submissions (run, player, sig, at, seq) \
                 VALUES (?1, ?2, ?3, ?4, (SELECT coalesce(max(seq), 0) + 1 FROM submissions))",
                params![&hash[..], &key[..], &sig[..], now],
            )?;
        }
        Ok(!have)
    }

    /// The daily run's seed: made at random the first time and kept.
    pub fn daily_seed(&mut self) -> Result<[u8; 32], StoreError> {
        let have: Option<Vec<u8>> =
            self.db.query_row("SELECT value FROM meta WHERE key = 'daily_seed'", [], |r| r.get(0)).optional()?;
        if let Some(v) = have.filter(|v| v.len() == 32) {
            return Ok(key32(v));
        }
        let mut seed = [0u8; 32];
        getrandom::fill(&mut seed).expect("system randomness");
        self.set_daily_seed(&seed)?;
        Ok(seed)
    }

    /// Sets the daily run's seed (the operator's `--daily-seed`).
    pub fn set_daily_seed(&mut self, seed: &[u8; 32]) -> Result<(), StoreError> {
        self.db.execute("INSERT OR REPLACE INTO meta (key, value) VALUES ('daily_seed', ?1)", [&seed[..]])?;
        Ok(())
    }

    /// Keeps a new attempt token of `player` for `trial`, unless the key holds `max_open` attempts that are unused and
    /// in time already ([`StoreError::Full`]).
    pub fn add_attempt(
        &mut self,
        token: &[u8; 32],
        player: &[u8; 32],
        trial: &str,
        now: i64,
        expires: i64,
        max_open: u64,
    ) -> Result<(), StoreError> {
        let open: u64 = self.db.query_row(
            "SELECT count(*) FROM attempts WHERE player = ?1 AND run IS NULL AND expires >= ?2",
            params![&player[..], now],
            |r| r.get(0),
        )?;
        if open >= max_open {
            return Err(StoreError::Full);
        }
        self.db.execute(
            "INSERT INTO attempts (token, player, trial, issued, expires) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![&token[..], &player[..], trial, now, expires],
        )?;
        Ok(())
    }

    /// An attempt token as kept.
    pub fn attempt(&self, token: &[u8; 32]) -> Result<Option<Attempt>, StoreError> {
        Ok(self
            .db
            .query_row("SELECT player, trial, expires, run FROM attempts WHERE token = ?1", [&token[..]], |r| {
                Ok(Attempt {
                    player: key32(r.get(0)?),
                    trial: r.get(1)?,
                    expires: r.get(2)?,
                    run: r.get::<_, Option<Vec<u8>>>(3)?.map(key32),
                })
            })
            .optional()?)
    }

    /// Stores the run of an attempt: the token must be `key`'s, unused and in time at `now`; the run is stored as
    /// [`Self::put_run`] does and the token marked used by it, in one transaction. Ok(true): the bytes are new.
    #[allow(clippy::too_many_arguments)]
    pub fn put_attempt_run(
        &mut self,
        token: &[u8; 32],
        key: &[u8; 32],
        hash: &[u8; 32],
        sig: &[u8; 64],
        body: &[u8],
        inputs: &[u8; 32],
        now: i64,
    ) -> Result<bool, AttemptError> {
        let tx = self.db.transaction()?;
        let row: Option<(Vec<u8>, i64, Option<Vec<u8>>)> = tx
            .query_row("SELECT player, expires, run FROM attempts WHERE token = ?1", [&token[..]], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((player, expires, run)) = row else { return Err(AttemptError::Unknown) };
        if player.as_slice() != key {
            return Err(AttemptError::Unknown);
        }
        if run.is_some() {
            return Err(AttemptError::Used);
        }
        if now > expires {
            return Err(AttemptError::Expired);
        }
        // The same bytes under another token (they name their token, so only a run already used): refused as used.
        let taken: bool =
            tx.query_row("SELECT 1 FROM attempts WHERE run = ?1", [&hash[..]], |_| Ok(())).optional()?.is_some();
        if taken {
            return Err(AttemptError::Used);
        }
        let new = Self::put_run_tx(&tx, &self.limits, key, hash, sig, body, now)?;
        tx.execute(
            "UPDATE attempts SET run = ?2, inputs = ?3, seq = (SELECT coalesce(max(seq), 0) + 1 FROM attempts) \
             WHERE token = ?1",
            params![&token[..], &hash[..], &inputs[..]],
        )?;
        tx.commit()?;
        Ok(new)
    }

    /// Gives an attempt back unused (its run could not be queued: the player may submit again).
    pub fn release_attempt(&mut self, token: &[u8; 32]) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE attempts SET run = NULL, inputs = NULL, seq = NULL, witnessed = 0 WHERE token = ?1",
            [&token[..]],
        )?;
        Ok(())
    }

    /// Marks the run of the attempt `token` witnessed: its inputs came live and kept pace (#732).
    pub fn set_witnessed(&mut self, token: &[u8; 32]) -> Result<(), StoreError> {
        self.db.execute("UPDATE attempts SET witnessed = 1 WHERE token = ?1", [&token[..]])?;
        Ok(())
    }

    /// Whether the attempt run `run` was witnessed.
    pub fn witnessed(&self, run: &[u8; 32]) -> Result<bool, StoreError> {
        Ok(self
            .db
            .query_row("SELECT witnessed FROM attempts WHERE run = ?1", [&run[..]], |r| r.get::<_, i64>(0))
            .optional()?
            .is_some_and(|w| w != 0))
    }

    /// The attempt a run was submitted with: its key, trial, inputs' hash and submission order.
    pub fn attempt_of_run(&self, run: &[u8; 32]) -> Result<Option<([u8; 32], String, [u8; 32], i64)>, StoreError> {
        Ok(self
            .db
            .query_row("SELECT player, trial, inputs, seq FROM attempts WHERE run = ?1", [&run[..]], |r| {
                Ok((key32(r.get(0)?), r.get(1)?, key32(r.get(2)?), r.get(3)?))
            })
            .optional()?)
    }

    /// The attempt runs that have no result yet (queued, or left over from a stop), the earliest first.
    pub fn pending(&self) -> Result<Vec<([u8; 32], String)>, StoreError> {
        let mut st = self.db.prepare(
            "SELECT a.run, a.trial FROM attempts a LEFT JOIN results r ON r.run = a.run \
             WHERE a.run IS NOT NULL AND r.run IS NULL ORDER BY a.seq",
        )?;
        let rows = st.query_map([], |r| Ok((key32(r.get(0)?), r.get(1)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Whether another key's earlier attempt run with exactly these inputs was verified or still waits for its verdict
    /// (any trial): a copy submitted while the original is still queued is caught too.
    pub fn inputs_taken(&self, inputs: &[u8; 32], player: &[u8; 32], before_seq: i64) -> Result<bool, StoreError> {
        Ok(self
            .db
            .query_row(
                "SELECT 1 FROM attempts a LEFT JOIN results r ON r.run = a.run \
                 WHERE a.inputs = ?1 AND a.player <> ?2 AND a.seq < ?3 AND (r.verified = 1 OR r.run IS NULL) LIMIT 1",
                params![&inputs[..], &player[..], before_seq],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// The bodies of the best `n` verified runs of `trial` by other keys than `player`, submitted before `before_seq`,
    /// then of such runs still waiting for their verdict.
    pub fn rivals(&self, trial: &str, player: &[u8; 32], before_seq: i64, n: usize) -> Result<Vec<Vec<u8>>, StoreError> {
        let mut st = self.db.prepare(
            "SELECT b.body FROM attempts a LEFT JOIN results r ON r.run = a.run JOIN runs b ON b.hash = a.run \
             WHERE a.trial = ?1 AND a.player <> ?2 AND a.seq < ?3 AND (r.verified = 1 OR r.run IS NULL) \
             ORDER BY r.run IS NULL, r.value LIMIT ?4",
        )?;
        let rows = st.query_map(params![trial, &player[..], before_seq, n as i64], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// The board of `trial`: each key's best verified time (an earlier submission first among equal times), rows
    /// `from..from + n`, and the rows in all.
    pub fn board(&self, trial: &str, from: u32, n: usize) -> Result<(u32, Vec<BoardEntry>), StoreError> {
        let total: u32 = self.db.query_row(
            "SELECT count(DISTINCT a.player) FROM attempts a JOIN results r ON r.run = a.run \
             WHERE a.trial = ?1 AND r.verified = 1 AND r.value IS NOT NULL \
               AND a.player NOT IN (SELECT key FROM banned)",
            [trial],
            |r| r.get(0),
        )?;
        let mut st = self.db.prepare(
            "WITH best AS ( \
                SELECT a.player, r.value, a.seq, a.run, a.witnessed, \
                       ROW_NUMBER() OVER (PARTITION BY a.player ORDER BY r.value, a.seq) AS rn \
                FROM attempts a JOIN results r ON r.run = a.run \
                WHERE a.trial = ?1 AND r.verified = 1 AND r.value IS NOT NULL \
                  AND a.player NOT IN (SELECT key FROM banned)) \
             SELECT RANK() OVER (ORDER BY b.value), b.player, p.name, b.value, b.run, b.witnessed \
             FROM best b JOIN players p ON p.key = b.player WHERE b.rn = 1 \
             ORDER BY b.value, b.seq LIMIT ?2 OFFSET ?3",
        )?;
        let rows = st.query_map(params![trial, n as i64, i64::from(from)], |r| {
            Ok(BoardEntry {
                place: r.get(0)?,
                player: key32(r.get(1)?),
                name: r.get(2)?,
                ms: r.get::<_, i64>(3)? as u64,
                run: key32(r.get(4)?),
                witnessed: r.get::<_, i64>(5)? != 0,
            })
        })?;
        Ok((total, rows.collect::<Result<_, _>>()?))
    }

    /// Keeps a verified run's ghost.
    pub fn put_ghost(&mut self, run: &[u8; 32], body: &[u8]) -> Result<(), StoreError> {
        self.db.execute("INSERT OR REPLACE INTO ghosts (run, body) VALUES (?1, ?2)", params![&run[..], body])?;
        Ok(())
    }

    /// A verified run's ghost.
    pub fn ghost(&self, run: &[u8; 32]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.db.query_row("SELECT body FROM ghosts WHERE run = ?1", [&run[..]], |r| r.get(0)).optional()?)
    }

    /// The bytes of a stored run.
    pub fn run(&self, hash: &[u8; 32]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.db.query_row("SELECT body FROM runs WHERE hash = ?1", [&hash[..]], |r| r.get(0)).optional()?)
    }

    /// The keys that submitted a run, the first submission first (by arrival, not by the clock: `seq` counts up).
    pub fn submitters(&self, hash: &[u8; 32]) -> Result<Vec<[u8; 32]>, StoreError> {
        let mut st = self.db.prepare("SELECT player FROM submissions WHERE run = ?1 ORDER BY seq")?;
        let rows = st.query_map([&hash[..]], |r| r.get::<_, Vec<u8>>(0))?;
        let mut out = Vec::new();
        for r in rows {
            if let Ok(k) = <[u8; 32]>::try_from(r?.as_slice()) {
                out.push(k);
            }
        }
        Ok(out)
    }

    /// Keeps the verify worker's result for a stored run (replacing an earlier one).
    pub fn put_result(&mut self, hash: &[u8; 32], res: &RunResult, now: i64) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT OR REPLACE INTO results (run, verified, value, root_hash, note, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![&hash[..], res.verified, res.value.map(|v| v as i64), &res.root_hash[..], res.note, now],
        )?;
        Ok(())
    }

    /// The result kept for a run.
    pub fn result(&self, hash: &[u8; 32]) -> Result<Option<RunResult>, StoreError> {
        Ok(self
            .db
            .query_row("SELECT verified, value, root_hash, note FROM results WHERE run = ?1", [&hash[..]], |r| {
                let root: Vec<u8> = r.get(2)?;
                Ok(RunResult {
                    verified: r.get(0)?,
                    value: r.get::<_, Option<i64>>(1)?.map(|v| v as u64),
                    root_hash: root.as_slice().try_into().unwrap_or([0; 32]),
                    note: r.get(3)?,
                })
            })
            .optional()?)
    }

    /// Players in the store.
    pub fn players(&self) -> Result<u64, StoreError> {
        Ok(self.db.query_row("SELECT count(*) FROM players", [], |r| r.get(0))?)
    }

    /// Runs in the store (each set of bytes once).
    pub fn runs(&self) -> Result<u64, StoreError> {
        Ok(self.db.query_row("SELECT count(*) FROM runs", [], |r| r.get(0))?)
    }

    /// Bytes of run files in the store.
    pub fn run_bytes(&self) -> Result<u64, StoreError> {
        Ok(self.db.query_row("SELECT coalesce(sum(size), 0) FROM runs", [], |r| r.get(0))?)
    }

    // The operator kit (#735): find, export, delete, prune, ban. Docs: docs/running-a-server.md.

    /// The players a hand-typed name points at: a whole key (64 hex digits), a prefix of one (at least 8 digits), or
    /// the fingerprint the game shows the player (the first 8 bytes of the key's SHA-256, `3f2a-9c01-77de-4b10`).
    /// Dashes and case do not matter. Empty: nobody; more than one: the text was too short to tell them apart.
    pub fn find_players(&self, text: &str) -> Result<Vec<([u8; 32], String)>, StoreError> {
        use sha2::Digest;
        let t: String = text.chars().filter(|c| *c != '-' && !c.is_whitespace()).collect::<String>().to_lowercase();
        if t.len() < 8 || !t.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Ok(Vec::new());
        }
        let mut st = self.db.prepare("SELECT key, name FROM players")?;
        let all = st.query_map([], |r| Ok((key32(r.get(0)?), r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        for row in all {
            let (key, name) = row?;
            let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
            let fp: String = sha2::Sha256::digest(key)[..8].iter().map(|b| format!("{b:02x}")).collect();
            if hex.starts_with(&t) || (t.len() == 16 && fp == t) {
                out.push((key, name));
            }
        }
        Ok(out)
    }

    /// Every player: for the operator's list.
    pub fn list_players(&self) -> Result<Vec<PlayerRow>, StoreError> {
        let mut st = self.db.prepare(
            "SELECT p.key, p.name, p.first_seen, p.last_seen, \
                    (SELECT count(*) FROM submissions s WHERE s.player = p.key), \
                    EXISTS (SELECT 1 FROM banned b WHERE b.key = p.key) \
             FROM players p ORDER BY p.last_seen DESC",
        )?;
        let rows = st.query_map([], |r| {
            Ok(PlayerRow {
                key: key32(r.get(0)?),
                name: r.get(1)?,
                first_seen: r.get(2)?,
                last_seen: r.get(3)?,
                runs: r.get(4)?,
                banned: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Everything the store holds about `key`: a plain-text description (the player's row, the runs they submitted with
    /// their times and results, their attempts) and the run files themselves, as `(hash, bytes)`. None: no such player.
    pub fn export_player(&self, key: &[u8; 32]) -> Result<Option<(String, Vec<([u8; 32], Vec<u8>)>)>, StoreError> {
        let row: Option<(String, i64, i64)> = self
            .db
            .query_row("SELECT name, first_seen, last_seen FROM players WHERE key = ?1", [&key[..]], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        let Some((name, first, last)) = row else { return Ok(None) };
        let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
        let mut t = String::new();
        t.push_str(&format!("key {}\nname {name}\nfirst_seen {first}\nlast_seen {last}\n", hex(key)));
        t.push_str(&format!("banned {}\n", self.is_banned(key)?));
        let mut runs = Vec::new();
        let mut st = self.db.prepare(
            "SELECT s.run, s.at, r.body FROM submissions s JOIN runs r ON r.hash = s.run WHERE s.player = ?1 \
             ORDER BY s.seq",
        )?;
        let subs = st.query_map([&key[..]], |r| Ok((key32(r.get(0)?), r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?)))?;
        for s in subs {
            let (hash, at, body) = s?;
            let res = self.result(&hash)?;
            let verdict = match res {
                None => "no result yet".to_string(),
                Some(r) if r.verified => format!("verified {} ms", r.value.unwrap_or(0)),
                Some(r) => format!("not verified: {}", r.note),
            };
            t.push_str(&format!("run {} submitted {at} size {} {verdict}\n", hex(&hash), body.len()));
            runs.push((hash, body));
        }
        let mut st = self.db.prepare("SELECT trial, issued, expires, run FROM attempts WHERE player = ?1 ORDER BY issued")?;
        let atts = st.query_map([&key[..]], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, Option<Vec<u8>>>(3)?))
        })?;
        for a in atts {
            let (trial, issued, expires, run) = a?;
            t.push_str(&format!(
                "attempt {trial} issued {issued} expires {expires} run {}\n",
                run.map_or("-".into(), |r| hex(&r))
            ));
        }
        Ok(Some((t, runs)))
    }

    /// Deletes everything about `key`: the player, their submissions and attempts, and each run no other player also
    /// submitted (with its result and ghost). Ok(None): no such player.
    pub fn delete_player(&mut self, key: &[u8; 32]) -> Result<Option<Deleted>, StoreError> {
        let tx = self.db.transaction()?;
        let n = tx.execute("DELETE FROM players WHERE key = ?1", [&key[..]])?;
        if n == 0 {
            return Ok(None);
        }
        let runs = Self::drop_orphan_runs(&tx)?;
        tx.commit()?;
        Ok(Some(Deleted { players: 1, runs }))
    }

    /// Runs nobody submitted any more go, with their results and ghosts (cascade).
    fn drop_orphan_runs(tx: &rusqlite::Transaction) -> Result<u64, StoreError> {
        Ok(tx.execute("DELETE FROM runs WHERE hash NOT IN (SELECT run FROM submissions)", [])? as u64)
    }

    /// The retention timers: players not seen since `cutoff` (Unix seconds) go with their runs, submissions made
    /// before `cutoff` go (a run nobody submitted since goes with them), and attempts that ended unused before `stale` are dropped. Bans stay.
    pub fn prune(&mut self, cutoff: i64, stale: i64) -> Result<Deleted, StoreError> {
        let tx = self.db.transaction()?;
        let players = tx.execute("DELETE FROM players WHERE last_seen < ?1", [cutoff])? as u64;
        // A player who still plays keeps their newer submissions only; a run nobody submitted any more goes.
        tx.execute("DELETE FROM submissions WHERE at < ?1", [cutoff])?;
        let runs = Self::drop_orphan_runs(&tx)?;
        tx.execute("DELETE FROM attempts WHERE run IS NULL AND expires < ?1", [stale])?;
        tx.commit()?;
        Ok(Deleted { players, runs })
    }

    /// Bans `key`: it cannot sign in, and its times leave the boards (its data stays until deleted). Ok(false): it
    /// was banned already.
    pub fn ban(&mut self, key: &[u8; 32], note: &str, now: i64) -> Result<bool, StoreError> {
        Ok(self.db.execute("INSERT OR IGNORE INTO banned (key, at, note) VALUES (?1, ?2, ?3)", params![&key[..], now, note])? > 0)
    }

    /// Lifts a ban. Ok(false): it was not banned.
    pub fn unban(&mut self, key: &[u8; 32]) -> Result<bool, StoreError> {
        Ok(self.db.execute("DELETE FROM banned WHERE key = ?1", [&key[..]])? > 0)
    }

    pub fn is_banned(&self, key: &[u8; 32]) -> Result<bool, StoreError> {
        Ok(self.db.query_row("SELECT 1 FROM banned WHERE key = ?1", [&key[..]], |_| Ok(())).optional()?.is_some())
    }

    /// The ban list: key, when, the operator's note.
    pub fn bans(&self) -> Result<Vec<([u8; 32], i64, String)>, StoreError> {
        let mut st = self.db.prepare("SELECT key, at, note FROM banned ORDER BY at")?;
        let rows = st.query_map([], |r| Ok((key32(r.get(0)?), r.get(1)?, r.get(2)?)))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Writes the store's WAL into the main file and returns the file's space (after deletes, `delete` and the
    /// retention call it so removed bytes do not stay in the log).
    pub fn compact(&self) -> Result<(), StoreError> {
        let _: (i64, i64, i64) = self.db.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        Ok(())
    }

    /// A consistent copy of the whole store in `dest` (SQLite's `VACUUM INTO`; the server may keep running).
    pub fn backup(&self, dest: &Path) -> Result<(), StoreError> {
        self.db.execute("VACUUM INTO ?1", [dest.to_string_lossy().as_ref()])?;
        Ok(())
    }

    /// The display name a key last signed in with.
    pub fn name(&self, key: &[u8; 32]) -> Result<Option<String>, StoreError> {
        Ok(self.db.query_row("SELECT name FROM players WHERE key = ?1", [&key[..]], |r| r.get(0)).optional()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(n: u8) -> (Vec<u8>, [u8; 32]) {
        use sha2::Digest;
        let b = format!("OBSIM 1 schema=ob.run/1.2\nT {n}\nEND\n").into_bytes();
        let h = sha2::Sha256::digest(&b).into();
        (b, h)
    }

    #[test]
    fn a_duplicate_run_is_stored_once_and_both_submitters_are_kept_in_order() {
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        let (a, b) = ([1u8; 32], [2u8; 32]);
        assert!(s.sign_in(&a, "Ann", 10).unwrap());
        assert!(!s.sign_in(&a, "Ann B", 11).unwrap());
        assert_eq!(s.name(&a).unwrap().as_deref(), Some("Ann B"));
        assert!(s.sign_in(&b, "Bob", 12).unwrap());
        let (body, h) = run(1);
        assert!(s.put_run(&a, &h, &[7; 64], &body, 20).unwrap());
        assert!(!s.put_run(&a, &h, &[7; 64], &body, 21).unwrap());
        assert!(!s.put_run(&b, &h, &[8; 64], &body, 22).unwrap());
        assert_eq!(s.runs().unwrap(), 1);
        assert_eq!(s.run_bytes().unwrap(), body.len() as u64);
        assert_eq!(s.run(&h).unwrap().unwrap(), body);
        assert_eq!(s.submitters(&h).unwrap(), vec![a, b]);
        let res = RunResult { verified: true, value: Some(61_234), root_hash: [5; 32], note: String::new() };
        s.put_result(&h, &res, 30).unwrap();
        assert_eq!(s.result(&h).unwrap(), Some(res));
    }

    #[test]
    fn submitters_are_ordered_by_arrival_within_the_same_second() {
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        let (late_key, early_key) = ([1u8; 32], [9u8; 32]);
        s.sign_in(&early_key, "First", 5).unwrap();
        s.sign_in(&late_key, "Second", 5).unwrap();
        let (body, h) = run(4);
        s.put_run(&early_key, &h, &[0; 64], &body, 5).unwrap();
        s.put_run(&late_key, &h, &[0; 64], &body, 5).unwrap();
        assert_eq!(s.submitters(&h).unwrap(), vec![early_key, late_key]);
    }

    #[test]
    fn caps_refuse_and_keep_what_is_there() {
        let lim = StoreLimits { max_players: 1, max_runs_per_player: 1, max_total_bytes: 100 };
        let mut s = RunStore::in_memory(lim).unwrap();
        let a = [1u8; 32];
        s.sign_in(&a, "Ann", 1).unwrap();
        assert!(matches!(s.sign_in(&[2; 32], "Bob", 1), Err(StoreError::Full)));
        let (b1, h1) = run(1);
        let (b2, h2) = run(2);
        s.put_run(&a, &h1, &[0; 64], &b1, 2).unwrap();
        assert!(!s.may_submit(&a).unwrap());
        assert!(matches!(s.put_run(&a, &h2, &[0; 64], &b2, 3), Err(StoreError::Full)));
        let mut s = RunStore::in_memory(StoreLimits { max_total_bytes: 20, ..StoreLimits::default() }).unwrap();
        s.sign_in(&a, "Ann", 1).unwrap();
        assert!(matches!(s.put_run(&a, &h1, &[0; 64], &b1, 2), Err(StoreError::Full)));
        assert_eq!(s.runs().unwrap(), 0);
    }

    #[test]
    fn an_attempt_takes_one_run_of_its_key_in_its_time_and_the_seed_is_kept() {
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        let (a, b) = ([1u8; 32], [2u8; 32]);
        s.sign_in(&a, "Ann", 1).unwrap();
        s.sign_in(&b, "Bob", 1).unwrap();
        s.add_attempt(&[7; 32], &a, "tt-4701-f.c3", 10, 100, 5).unwrap();
        let (body, h) = run(1);
        assert!(matches!(s.put_attempt_run(&[7; 32], &b, &h, &[0; 64], &body, &[0; 32], 20), Err(AttemptError::Unknown)));
        assert!(matches!(s.put_attempt_run(&[8; 32], &a, &h, &[0; 64], &body, &[0; 32], 20), Err(AttemptError::Unknown)));
        assert!(matches!(s.put_attempt_run(&[7; 32], &a, &h, &[0; 64], &body, &[0; 32], 101), Err(AttemptError::Expired)));
        assert!(s.put_attempt_run(&[7; 32], &a, &h, &[0; 64], &body, &[0; 32], 100).unwrap());
        assert!(matches!(s.put_attempt_run(&[7; 32], &a, &h, &[0; 64], &body, &[0; 32], 100), Err(AttemptError::Used)));
        assert_eq!(s.attempt(&[7; 32]).unwrap().unwrap().run, Some(h));
        assert_eq!(s.pending().unwrap(), vec![(h, "tt-4701-f.c3".to_string())]);
        s.release_attempt(&[7; 32]).unwrap();
        assert!(s.pending().unwrap().is_empty());
        // Open attempts per key are capped; used and expired ones do not count.
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        s.sign_in(&a, "Ann", 1).unwrap();
        s.add_attempt(&[1; 32], &a, "t", 10, 20, 2).unwrap();
        s.add_attempt(&[2; 32], &a, "t", 10, 100, 2).unwrap();
        assert!(matches!(s.add_attempt(&[3; 32], &a, "t", 15, 100, 2), Err(StoreError::Full)));
        s.add_attempt(&[3; 32], &a, "t", 21, 100, 2).unwrap();
        let seed = s.daily_seed().unwrap();
        assert_eq!(s.daily_seed().unwrap(), seed);
        s.set_daily_seed(&[9; 32]).unwrap();
        assert_eq!(s.daily_seed().unwrap(), [9; 32]);
    }

    #[test]
    fn the_file_is_private_and_survives_a_reopen() {
        let dir = std::env::temp_dir().join(format!("ob-run-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("runs.sqlite");
        let (body, h) = run(3);
        {
            let mut s = RunStore::open(&p, StoreLimits::default()).unwrap();
            s.sign_in(&[1; 32], "Ann", 1).unwrap();
            s.put_run(&[1; 32], &h, &[0; 64], &body, 2).unwrap();
        }
        let s = RunStore::open(&p, StoreLimits::default()).unwrap();
        assert_eq!(s.run(&h).unwrap().unwrap(), body);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
        }
        drop(s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_store_made_before_witnessed_runs_gets_the_column_and_marks_a_run() {
        let old = SCHEMA.replace(",\n    witnessed INTEGER NOT NULL DEFAULT 0", "");
        assert_ne!(old, SCHEMA);
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(&old).unwrap();
        db.pragma_update(None, "user_version", 2).unwrap();
        let mut s = RunStore::init(db, StoreLimits::default()).unwrap();
        let (body, h) = run(4);
        s.sign_in(&[1; 32], "Ann", 1).unwrap();
        s.add_attempt(&[7; 32], &[1; 32], "tt-4701-f.c3", 1, 100, 8).unwrap();
        s.put_attempt_run(&[7; 32], &[1; 32], &h, &[0; 64], &body, &[0; 32], 2).unwrap();
        assert!(!s.witnessed(&h).unwrap());
        s.set_witnessed(&[7; 32]).unwrap();
        assert!(s.witnessed(&h).unwrap());
        s.release_attempt(&[7; 32]).unwrap();
        assert!(!s.witnessed(&h).unwrap(), "an attempt given back is not witnessed");
    }

    fn fill(s: &mut RunStore) -> ([u8; 32], [u8; 32]) {
        let (a, b) = ([1u8; 32], [2u8; 32]);
        s.sign_in(&a, "Ann", 100).unwrap();
        s.sign_in(&b, "Bob", 200).unwrap();
        let (r1, h1) = run(1);
        let (r2, h2) = run(2);
        s.put_run(&a, &h1, &[1; 64], &r1, 110).unwrap();
        s.put_run(&b, &h1, &[2; 64], &r1, 210).unwrap(); // the same bytes, both submitted
        s.put_run(&a, &h2, &[1; 64], &r2, 120).unwrap();
        s.add_attempt(&[7; 32], &a, "tt-1-f.c3", 100, 200, 10).unwrap();
        s.put_result(&h2, &RunResult { verified: true, value: Some(5000), root_hash: [1; 32], note: String::new() }, 130).unwrap();
        s.put_ghost(&h2, b"ghost").unwrap();
        (a, b)
    }

    #[test]
    fn a_player_is_found_by_key_prefix_or_by_the_fingerprint_the_game_shows() {
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        let (a, _) = fill(&mut s);
        let fp = ob_net::player_key::fingerprint_of(&a);
        assert_eq!(s.find_players(&fp).unwrap().len(), 1);
        assert_eq!(s.find_players(&fp.to_uppercase()).unwrap()[0].1, "Ann");
        assert_eq!(s.find_players("01010101").unwrap()[0].0, a);
        assert!(s.find_players("0101").unwrap().is_empty(), "too short to name anybody");
        assert!(s.find_players("nonsense!").unwrap().is_empty());
        assert!(s.find_players("ffffffff").unwrap().is_empty());
    }

    #[test]
    fn export_lists_everything_held_about_one_player_and_nobody_elses() {
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        let (a, b) = fill(&mut s);
        let (text, runs) = s.export_player(&a).unwrap().unwrap();
        assert!(text.contains("name Ann") && text.contains("first_seen 100") && text.contains("banned false"));
        assert!(text.contains("verified 5000 ms") && text.contains("attempt tt-1-f.c3 issued 100 expires 200"));
        assert_eq!(runs.len(), 2);
        let (text_b, runs_b) = s.export_player(&b).unwrap().unwrap();
        assert_eq!(runs_b.len(), 1);
        assert!(!text_b.contains("Ann") && !text_b.contains("tt-1-f.c3"));
        assert!(s.export_player(&[9; 32]).unwrap().is_none());
    }

    #[test]
    fn delete_removes_the_player_and_only_the_runs_nobody_else_kept() {
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        let (a, b) = fill(&mut s);
        let d = s.delete_player(&a).unwrap().unwrap();
        assert_eq!(d, Deleted { players: 1, runs: 1 }, "the run both submitted stays for Bob");
        assert_eq!(s.players().unwrap(), 1);
        assert_eq!(s.runs().unwrap(), 1);
        assert!(s.name(&a).unwrap().is_none());
        assert!(s.attempt(&[7; 32]).unwrap().is_none(), "the attempts go");
        assert_eq!(s.ghost(&run(2).1).unwrap(), None, "the ghost goes with its run");
        assert_eq!(s.result(&run(2).1).unwrap(), None);
        assert_eq!(s.submitters(&run(1).1).unwrap(), vec![b]);
        assert!(s.delete_player(&a).unwrap().is_none(), "nothing left to delete");
        s.delete_player(&b).unwrap();
        assert_eq!((s.runs().unwrap(), s.run_bytes().unwrap()), (0, 0));
    }

    #[test]
    fn retention_drops_what_is_older_than_the_cutoff_and_keeps_the_rest() {
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        let (_, b) = fill(&mut s);
        // Ann last signed in at 100, Bob at 200; runs came in at 110, 210 (shared, kept alive by Bob) and 120.
        assert_eq!(s.prune(100, 0).unwrap(), Deleted { players: 0, runs: 0 }, "nothing is older than 100");
        assert_eq!(s.prune(150, 0).unwrap(), Deleted { players: 1, runs: 1 }, "Ann and her own run go");
        assert_eq!(s.players().unwrap(), 1);
        assert_eq!(s.runs().unwrap(), 1, "the run Bob also submitted stays");
        // Bob keeps playing; his submission at 210 is older than the next cutoff, but he is not: it goes, he stays.
        s.sign_in(&b, "Bob", 400).unwrap();
        assert_eq!(s.prune(300, 0).unwrap(), Deleted { players: 0, runs: 1 });
        assert_eq!((s.players().unwrap(), s.runs().unwrap()), (1, 0));
    }

    #[test]
    fn the_ban_list_keeps_a_key_off_the_boards_and_survives_a_delete() {
        let mut s = RunStore::in_memory(StoreLimits::default()).unwrap();
        let (a, _) = fill(&mut s);
        assert!(!s.is_banned(&a).unwrap());
        assert!(s.ban(&a, "cheating", 300).unwrap());
        assert!(!s.ban(&a, "again", 301).unwrap());
        assert!(s.is_banned(&a).unwrap());
        assert_eq!(s.bans().unwrap(), vec![(a, 300, "cheating".to_string())]);
        s.delete_player(&a).unwrap();
        assert!(s.is_banned(&a).unwrap(), "a ban outlives the player's data");
        assert!(s.unban(&a).unwrap());
        assert!(!s.unban(&a).unwrap());
    }
}
