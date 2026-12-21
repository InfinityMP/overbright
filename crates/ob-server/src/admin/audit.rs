//! The admin audit log (#1079, docs/developing/admin-protocol.md "The audit log on disk").
//!
//! - **One JSON object per line**, appended, never rewritten. Each line's `prev` is the SHA-256 of the previous line's
//!   bytes (without its line break); the first line of a log has 64 zeros ([`GENESIS`]).
//! - **A file per month** (UTC): `admin-audit.jsonl` names the log, its lines go to `admin-audit-2026-12.jsonl`,
//!   `admin-audit-2027-01.jsonl`, … The chain runs on across files, so the oldest files can be removed for retention
//!   ([`AuditLog::prune`]) without breaking the newer ones.
//! - **Write-ahead**: [`Audit::append`] returns only once the line is on disk (`fdatasync`). The caller writes the line
//!   first and changes its state only on `Ok`; on `Err` it refuses the action with `AdminRefusal::AuditFailing` and
//!   changes nothing. A write that fails halfway is cut back to the last whole line.
//!   One append is one small write and one `fdatasync` on the caller's thread: in the server that is the admin
//!   writer thread ([`super::writer`]), never the loop that serves the players.
//! - **Anchors**: at every start, every [`ANCHOR_EVERY`]th line and once a day the head (`seq` and hash) goes to the
//!   server's own log (the journal) as `admin audit head SEQ HASH`, a place a moderator cannot write.
//!   [`Audit::verify`] walks the chain and compares it with such anchors.
//! - **A torn last line** (power lost while a line was written; it was never acknowledged, so no action stands on it)
//!   is cut off when the log opens, with a warning in the journal.
//! - Files are made with mode 0600 (owner only); a missing folder with 0700.
//!
//! Tamper-evident, not tamper-proof: whoever can write the files and the journal can rewrite both.

use ob_net_proto::admin::{Act, Actor, AuditCheck, AuditRow, AuditTarget, Category, Reason, Scope, Target};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The format version every line carries (`"v":1`).
pub const AUDIT_VERSION: u32 = 1;
/// Every this many lines (by seq) the head goes to the journal.
pub const ANCHOR_EVERY: u64 = 100;
/// Months of files kept by default (`admin-audit-retain-months`); 0 keeps every file.
pub const DEFAULT_RETAIN_MONTHS: u32 = 12;
/// The `prev` of a log's very first line.
pub const GENESIS: [u8; 32] = [0; 32];
/// The words that start a journal anchor line.
pub const ANCHOR_WORDS: &str = "admin audit head";

/// A line's seq and the SHA-256 of its bytes: the log's head, or an anchor read back from the journal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Anchor {
    pub seq: u64,
    pub hash: [u8; 32],
}

impl Anchor {
    /// The journal line: `admin audit head SEQ HASH` (hash in 64 lowercase hex digits).
    pub fn journal_line(&self) -> String {
        format!("{ANCHOR_WORDS} {} {}", self.seq, hex(&self.hash))
    }

    /// The anchor in a journal line (anything may come before the words, as a journal's time and unit do).
    pub fn parse(line: &str) -> Option<Anchor> {
        let at = line.find(ANCHOR_WORDS)?;
        let mut words = line[at + ANCHOR_WORDS.len()..].split_whitespace();
        let seq = words.next()?.parse().ok()?;
        let hash = unhex32(words.next()?)?;
        Some(Anchor { seq, hash })
    }

    /// Every anchor in a journal's text, in order (`ob-server admin audit verify --from-journal`).
    pub fn parse_all(text: &str) -> Vec<Anchor> {
        text.lines().filter_map(Anchor::parse).collect()
    }
}

/// Why the log could not be written or read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuditError {
    /// A file operation failed: the file, the error's kind and its words.
    Io { path: PathBuf, kind: io::ErrorKind, words: String },
    /// A line that does not read as an audit line: its file and line number (from 1).
    BadLine { path: PathBuf, line: usize },
}

impl fmt::Display for AuditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AuditError::Io { path, words, .. } => write!(f, "audit log {}: {words}", path.display()),
            AuditError::BadLine { path, line } => {
                write!(f, "audit log {} line {line}: not an audit line", path.display())
            }
        }
    }
}

impl std::error::Error for AuditError {}

/// A chain check's result: the protocol's [`AuditCheck`] and the words for a person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    pub check: AuditCheck,
    /// The oldest seq still on disk (older files may have been removed for retention); None: an empty log.
    pub first_seq: Option<u64>,
    /// Anchors compared with a line (anchors older than `first_seq` cannot be).
    pub anchors_checked: usize,
    /// What is wrong at `check.broken_at`, in words.
    pub problem: Option<String>,
}

/// What the hub needs of an audit log ([`AuditLog`] on disk, [`MemoryAudit`] in tests).
pub trait Audit: Send {
    /// Writes `row` as the next line and returns it as written: `seq` set to [`Audit::next_seq`], `undone_by` None.
    /// Returns once the line is on disk. On `Err` nothing of the line stands: refuse the action
    /// (`AdminRefusal::AuditFailing`) and change nothing. `row.time_ms` (Unix ms, UTC) picks the month's file.
    fn append(&mut self, row: AuditRow) -> Result<AuditRow, AuditError>;
    /// Whether the last write failed (`HealthWarning::AuditWriteFailing`); the next good write clears it.
    fn failing(&self) -> bool;
    /// The seq the next line gets (1 for an empty log).
    fn next_seq(&self) -> u64;
    /// The newest line's seq and hash; None for an empty log.
    fn head(&self) -> Option<Anchor>;
    /// Up to `n` lines, newest first, older than `before_seq` (None: from the newest), only those whose target is
    /// `target`'s key when given; `undone_by` filled in from the undo lines.
    fn page(&self, before_seq: Option<u64>, n: usize, target: Option<&[u8; 32]>) -> Result<Vec<AuditRow>, AuditError>;
    /// The line of `seq`, `undone_by` filled in; None when there is none (or its file was removed).
    fn find(&self, seq: u64) -> Result<Option<AuditRow>, AuditError>;
    /// Every line still on disk, oldest first, `undone_by` filled in (`ob-server admin state repair`).
    fn all(&self) -> Result<Vec<AuditRow>, AuditError>;
    /// Walks the chain and compares it with `anchors` (from the journal) and the anchors this log wrote itself.
    fn verify(&self, anchors: &[Anchor], now_ms: u64) -> Verified;
    /// Called on the hub's tick: writes the day's anchor once a day.
    fn tick(&mut self, now_ms: u64);
}

/// A UTC month: (year, month 1–12). Orders as time does.
type Month = (i64, u32);

/// Anchors this log wrote that it keeps for its own checks.
const KEPT_ANCHORS: usize = 4096;

/// The audit log on disk.
pub struct AuditLog {
    dir: PathBuf,
    stem: String,
    ext: Option<String>,
    /// The month file lines go to now (open lazily), its month and its bytes of whole lines.
    file: Option<File>,
    month: Option<Month>,
    len: u64,
    next_seq: u64,
    prev: [u8; 32],
    failing: bool,
    /// The day (since 1970) of the last anchor written.
    anchor_day: Option<u64>,
    anchors: Vec<Anchor>,
    /// Retention (`admin-audit-retain-months`, 0 = keep every file) and the day (since 1970) of the last prune.
    retain_months: u32,
    prune_day: Option<u64>,
    /// Tests: the next write puts this many bytes on disk, then fails as a full disk does.
    #[cfg(test)]
    fault: Option<usize>,
}

impl AuditLog {
    fn shell(dir: PathBuf, stem: String, ext: Option<String>) -> AuditLog {
        AuditLog {
            dir,
            stem,
            ext,
            file: None,
            month: None,
            len: 0,
            next_seq: 1,
            prev: GENESIS,
            failing: false,
            anchor_day: None,
            anchors: Vec::new(),
            retain_months: 0,
            prune_day: None,
            #[cfg(test)]
            fault: None,
        }
    }

    /// Opens the log named `base` for reading only (`ob-server admin audit verify --from-journal`, `state repair`):
    /// nothing is cut, made or written, no anchor goes to the journal. Appending to it is not meant (use [`Self::open`]).
    pub fn open_read_only(base: &Path) -> Result<AuditLog, AuditError> {
        let dir = match base.parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("admin-audit").to_string();
        let ext = base.extension().and_then(|s| s.to_str()).map(str::to_string);
        if !dir.is_dir() {
            return Err(io_err(&dir, io::Error::new(io::ErrorKind::NotFound, "no such folder")));
        }
        Ok(AuditLog::shell(dir, stem, ext))
    }

    /// Opens the log named `base` (`admin-audit.jsonl`; its lines go to `admin-audit-YYYY-MM.jsonl` beside it): finds
    /// the head, cuts off a torn last line, writes the start anchor to the journal. Creates the folder (0700) when it
    /// is missing. An `Err` means the log cannot be used: the server starts and refuses every action.
    pub fn open(base: &Path) -> Result<AuditLog, AuditError> {
        let dir = match base.parent() {
            Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let stem = base.file_stem().and_then(|s| s.to_str()).unwrap_or("admin-audit").to_string();
        let ext = base.extension().and_then(|s| s.to_str()).map(str::to_string);
        if !dir.exists() {
            make_dir(&dir).map_err(|e| io_err(&dir, e))?;
        }
        let mut log = AuditLog::shell(dir, stem, ext);
        let segs = log.months();
        if let Some(&(month, ref newest)) = segs.last() {
            log.month = Some(month);
            log.len = cut_torn_tail(newest)?;
            #[cfg(unix)]
            if let Ok(m) = fs::metadata(newest) {
                use std::os::unix::fs::PermissionsExt;
                if m.permissions().mode() & 0o077 != 0 {
                    log::warn!(
                        "admin audit: {} can be read by others than the server's user (0600 wanted)",
                        newest.display()
                    );
                }
            }
        }
        // The head: the last line of the newest file that holds one.
        for (_, path) in segs.iter().rev() {
            let bytes = read_file(path)?;
            let Some((n, raw)) = split_lines(&bytes).filter(|(_, l)| !l.torn).last().map(|(i, l)| (i, l.bytes)) else {
                continue;
            };
            let Some((row, _)) = parse_line(raw) else {
                return Err(AuditError::BadLine { path: path.clone(), line: n + 1 });
            };
            log.next_seq = row.seq + 1;
            log.prev = sha(raw);
            break;
        }
        if let Some(head) = log.head() {
            log.emit(head, now_ms() / DAY_MS);
        }
        Ok(log)
    }

    /// Sets the retention (`admin-audit-retain-months`; 0 keeps every file) and prunes at once (the start); from then on
    /// [`Audit::tick`] prunes once a day. A prune that fails is logged and tried again the next day: the chain is
    /// never touched by it (the newest file stays, every kept file is whole, and the chain check starts at the oldest
    /// kept file's first line).
    pub fn with_retain(mut self, months: u32, now_ms: u64) -> AuditLog {
        self.retain_months = months;
        self.prune_now(now_ms);
        self
    }

    fn prune_now(&mut self, now_ms: u64) {
        self.prune_day = Some(now_ms / DAY_MS);
        if let Err(e) = self.prune(self.retain_months, now_ms) {
            log::warn!("admin audit: pruning old month files failed ({e})");
        }
    }

    /// The month files on disk, oldest first.
    pub fn segments(&self) -> Vec<PathBuf> {
        self.months().into_iter().map(|(_, p)| p).collect()
    }

    /// Removes the month files older than the newest `retain_months` months (counting the month of `now_ms`); never
    /// the newest file. 0 keeps every file. Returns the files removed.
    pub fn prune(&mut self, retain_months: u32, now_ms: u64) -> Result<Vec<PathBuf>, AuditError> {
        if retain_months == 0 {
            return Ok(Vec::new());
        }
        let keep_from = month_index(month_of(now_ms)) - i64::from(retain_months) + 1;
        let mut segs = self.months();
        segs.pop(); // the newest file always stays
        let mut gone = Vec::new();
        for (m, path) in segs {
            if month_index(m) < keep_from {
                fs::remove_file(&path).map_err(|e| io_err(&path, e))?;
                log::info!("admin audit: removed {} (older than {retain_months} months)", path.display());
                gone.push(path);
            }
        }
        Ok(gone)
    }

    /// The anchors this log wrote to the journal in this run (newest last).
    pub fn anchors_written(&self) -> &[Anchor] {
        &self.anchors
    }

    fn months(&self) -> Vec<(Month, PathBuf)> {
        let Ok(rd) = fs::read_dir(&self.dir) else { return Vec::new() };
        let mut v: Vec<(Month, PathBuf)> = rd
            .filter_map(Result::ok)
            .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
            .filter_map(|e| Some((self.month_of_name(e.file_name().to_str()?)?, e.path())))
            .collect();
        v.sort();
        v
    }

    fn path_of(&self, (y, m): Month) -> PathBuf {
        let ext = self.ext.as_ref().map_or(String::new(), |e| format!(".{e}"));
        self.dir.join(format!("{}-{y:04}-{m:02}{ext}", self.stem))
    }

    fn month_of_name(&self, name: &str) -> Option<Month> {
        let rest = name.strip_prefix(&self.stem)?.strip_prefix('-')?;
        let ym = match &self.ext {
            Some(e) => rest.strip_suffix(e.as_str())?.strip_suffix('.')?,
            None => rest,
        };
        let b = ym.as_bytes();
        if b.len() != 7 || b[4] != b'-' || !ym[..4].bytes().chain(ym[5..].bytes()).all(|c| c.is_ascii_digit()) {
            return None;
        }
        let m: u32 = ym[5..].parse().ok()?;
        (1..=12).contains(&m).then(|| (ym[..4].parse().unwrap_or(0), m))
    }

    fn emit(&mut self, a: Anchor, day: u64) {
        log::info!("{}", a.journal_line());
        self.anchor_day = Some(day);
        if self.anchors.len() == KEPT_ANCHORS {
            self.anchors.remove(0);
        }
        self.anchors.push(a);
    }

    /// The file for `month`, open for appending, holding exactly `self.len` bytes when it is the file written before.
    fn file_for(&mut self, month: Month) -> io::Result<&mut File> {
        if self.month != Some(month) {
            self.file = None;
        }
        if self.file.is_none() {
            let path = self.path_of(month);
            let mut o = OpenOptions::new();
            o.create(true).append(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                o.mode(0o600);
            }
            let f = o.open(&path)?;
            let on_disk = f.metadata()?.len();
            if self.month == Some(month) {
                // After a failed write: cut back what it left.
                if on_disk != self.len {
                    f.set_len(self.len)?;
                }
            } else {
                self.len = on_disk;
            }
            self.month = Some(month);
            self.file = Some(f);
        }
        Ok(self.file.as_mut().expect("opened above"))
    }

    fn write(&mut self, month: Month, bytes: &[u8]) -> io::Result<()> {
        #[cfg(test)]
        let fault = self.fault.take();
        let f = self.file_for(month)?;
        #[cfg(test)]
        if let Some(n) = fault {
            f.write_all(&bytes[..n.min(bytes.len())])?;
            return Err(io::Error::new(io::ErrorKind::StorageFull, "no space left on device (test)"));
        }
        f.write_all(bytes)?;
        f.sync_data()
    }
}

impl Audit for AuditLog {
    fn append(&mut self, mut row: AuditRow) -> Result<AuditRow, AuditError> {
        let month = month_of(row.time_ms).max(self.month.unwrap_or((i64::MIN, 1)));
        row.seq = self.next_seq;
        row.undone_by = None;
        let line = line_json(&row, &self.prev);
        let mut bytes = Vec::with_capacity(line.len() + 1);
        bytes.extend_from_slice(line.as_bytes());
        bytes.push(b'\n');
        if let Err(e) = self.write(month, &bytes) {
            // Nothing of the line may stand: cut the file back to its last whole line (or retry that next time).
            let len = self.len;
            if self.month == Some(month) {
                if let Some(f) = self.file.as_ref() {
                    let _ = f.set_len(len);
                }
            }
            self.file = None;
            if !self.failing {
                log::error!("admin audit: writing line {} failed ({e}); actions are refused until it works", row.seq);
            }
            self.failing = true;
            return Err(io_err(&self.path_of(month), e));
        }
        if self.failing {
            log::info!("admin audit: writing works again (line {})", row.seq);
        }
        self.failing = false;
        self.len += bytes.len() as u64;
        self.prev = sha(line.as_bytes());
        self.next_seq += 1;
        let day = row.time_ms / DAY_MS;
        if row.seq % ANCHOR_EVERY == 0 || self.anchor_day != Some(day) {
            self.emit(Anchor { seq: row.seq, hash: self.prev }, day);
        }
        Ok(row)
    }

    fn failing(&self) -> bool {
        self.failing
    }

    fn next_seq(&self) -> u64 {
        self.next_seq
    }

    fn head(&self) -> Option<Anchor> {
        (self.next_seq > 1).then_some(Anchor { seq: self.next_seq - 1, hash: self.prev })
    }

    fn page(&self, before_seq: Option<u64>, n: usize, target: Option<&[u8; 32]>) -> Result<Vec<AuditRow>, AuditError> {
        let mut undone: HashMap<u64, u64> = HashMap::new();
        let mut out = Vec::new();
        if n == 0 {
            return Ok(out);
        }
        for path in self.segments().iter().rev() {
            for mut r in read_rows(path)?.into_iter().rev() {
                if let Some(of) = r.undo_of {
                    undone.insert(of, r.seq);
                }
                r.undone_by = undone.get(&r.seq).copied();
                if before_seq.is_none_or(|b| r.seq < b) && target.is_none_or(|k| is_about(&r, k)) {
                    out.push(r);
                    if out.len() == n {
                        return Ok(out);
                    }
                }
            }
        }
        Ok(out)
    }

    fn find(&self, seq: u64) -> Result<Option<AuditRow>, AuditError> {
        Ok(self.page(Some(seq.saturating_add(1)), 1, None)?.into_iter().find(|r| r.seq == seq))
    }

    fn all(&self) -> Result<Vec<AuditRow>, AuditError> {
        let mut rows = Vec::new();
        for path in self.segments() {
            rows.extend(read_rows(&path)?);
        }
        Ok(with_undone(rows))
    }

    fn verify(&self, anchors: &[Anchor], now_ms: u64) -> Verified {
        let known: HashMap<u64, [u8; 32]> =
            anchors.iter().chain(self.anchors.iter()).map(|a| (a.seq, a.hash)).collect();
        let mut expect: Option<u64> = None;
        let mut prev = GENESIS;
        let mut first_seq = None;
        let mut checked_to = 0;
        let mut anchors_checked = 0;
        let broken = |at: u64, checked_to: u64, first_seq, anchors_checked, problem: String| Verified {
            check: AuditCheck { checked_to, broken_at: Some(at), when_ms: now_ms },
            first_seq,
            anchors_checked,
            problem: Some(problem),
        };
        for path in self.segments() {
            let name = path.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
            let bytes = match fs::read(&path) {
                Ok(b) => b,
                Err(e) => {
                    let at = expect.unwrap_or(checked_to + 1);
                    return broken(at, checked_to, first_seq, anchors_checked, format!("{name} does not read: {e}"));
                }
            };
            for (i, l) in split_lines(&bytes) {
                let at = expect.unwrap_or(checked_to + 1);
                let parsed = if l.torn { None } else { parse_line(l.bytes) };
                let Some((row, line_prev)) = parsed else {
                    let what = if l.torn { "is cut off" } else { "does not read as an audit line" };
                    let words = format!("{name} line {}, where line {at} should be, {what}", i + 1);
                    return broken(at, checked_to, first_seq, anchors_checked, words);
                };
                match expect {
                    Some(e) if row.seq != e => {
                        let words = format!("{name} line {}: line {} where line {e} should be", i + 1, row.seq);
                        return broken(e, checked_to, first_seq, anchors_checked, words);
                    }
                    Some(_) if line_prev != prev => {
                        let words =
                            format!("line {} ({name} line {}) does not follow line {}", row.seq, i + 1, row.seq - 1);
                        return broken(row.seq, checked_to, first_seq, anchors_checked, words);
                    }
                    None if row.seq == 1 && line_prev != GENESIS => {
                        let words = format!("line 1 ({name} line {}) does not start a chain", i + 1);
                        return broken(1, checked_to, first_seq, anchors_checked, words);
                    }
                    None if row.seq == 0 => {
                        let words = format!("{name} line {}: seq 0", i + 1);
                        return broken(0, checked_to, first_seq, anchors_checked, words);
                    }
                    _ => {}
                }
                let h = sha(l.bytes);
                if let Some(a) = known.get(&row.seq) {
                    anchors_checked += 1;
                    if *a != h {
                        let words =
                            format!("line {} ({name} line {}) is not the line the journal named", row.seq, i + 1);
                        return broken(row.seq, checked_to, first_seq, anchors_checked, words);
                    }
                }
                first_seq.get_or_insert(row.seq);
                checked_to = row.seq;
                prev = h;
                expect = Some(row.seq + 1);
            }
        }
        if let Some(&last) = known.keys().filter(|&&s| s > checked_to).max() {
            let words = format!("the journal names line {last}, the log ends at line {checked_to}: lines were removed");
            return broken(checked_to + 1, checked_to, first_seq, anchors_checked, words);
        }
        Verified {
            check: AuditCheck { checked_to, broken_at: None, when_ms: now_ms },
            first_seq,
            anchors_checked,
            problem: None,
        }
    }

    fn tick(&mut self, now_ms: u64) {
        let day = now_ms / DAY_MS;
        if self.retain_months > 0 && self.prune_day != Some(day) {
            self.prune_now(now_ms);
        }
        if self.anchor_day != Some(day) {
            if let Some(head) = self.head() {
                self.emit(head, day);
            }
        }
    }
}

/// An audit log in memory, for tests of the hub: `fail` makes every append fail as a full disk would.
#[derive(Default)]
pub struct MemoryAudit {
    pub rows: Vec<AuditRow>,
    pub fail: bool,
}

impl Audit for MemoryAudit {
    fn append(&mut self, mut row: AuditRow) -> Result<AuditRow, AuditError> {
        if self.fail {
            return Err(AuditError::Io {
                path: PathBuf::from("memory"),
                kind: io::ErrorKind::StorageFull,
                words: "no space left (test)".into(),
            });
        }
        row.seq = self.next_seq();
        row.undone_by = None;
        self.rows.push(row.clone());
        Ok(row)
    }

    fn failing(&self) -> bool {
        self.fail
    }

    fn next_seq(&self) -> u64 {
        self.rows.last().map_or(1, |r| r.seq + 1)
    }

    fn head(&self) -> Option<Anchor> {
        self.rows.last().map(|r| Anchor { seq: r.seq, hash: GENESIS })
    }

    fn page(&self, before_seq: Option<u64>, n: usize, target: Option<&[u8; 32]>) -> Result<Vec<AuditRow>, AuditError> {
        Ok(page_of(with_undone(self.rows.clone()), before_seq, n, target))
    }

    fn find(&self, seq: u64) -> Result<Option<AuditRow>, AuditError> {
        Ok(with_undone(self.rows.clone()).into_iter().find(|r| r.seq == seq))
    }

    fn all(&self) -> Result<Vec<AuditRow>, AuditError> {
        Ok(with_undone(self.rows.clone()))
    }

    fn verify(&self, _anchors: &[Anchor], now_ms: u64) -> Verified {
        let last = self.rows.last().map_or(0, |r| r.seq);
        Verified {
            check: AuditCheck { checked_to: last, broken_at: None, when_ms: now_ms },
            first_seq: self.rows.first().map(|r| r.seq),
            anchors_checked: 0,
            problem: None,
        }
    }

    fn tick(&mut self, _now_ms: u64) {}
}

/// Fills `undone_by` from the undo lines (`undo_of`). `rows` oldest first.
fn with_undone(mut rows: Vec<AuditRow>) -> Vec<AuditRow> {
    let undone: std::collections::HashMap<u64, u64> =
        rows.iter().filter_map(|r| r.undo_of.map(|of| (of, r.seq))).collect();
    for r in &mut rows {
        r.undone_by = undone.get(&r.seq).copied();
    }
    rows
}

/// A page, newest first, of `rows` (oldest first).
fn page_of(rows: Vec<AuditRow>, before_seq: Option<u64>, n: usize, target: Option<&[u8; 32]>) -> Vec<AuditRow> {
    rows.into_iter()
        .rev()
        .filter(|r| before_seq.is_none_or(|b| r.seq < b))
        .filter(|r| target.is_none_or(|k| is_about(r, k)))
        .take(n)
        .collect()
}

fn is_about(r: &AuditRow, key: &[u8; 32]) -> bool {
    matches!(&r.target, Some(t) if t.who == ob_net_proto::admin::Target::Key(*key))
}

// ---------------------------------------------------------------------------------------------------------------------
// Files, lines and words.

const DAY_MS: u64 = 86_400_000;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn io_err(path: &Path, e: io::Error) -> AuditError {
    AuditError::Io { path: path.to_path_buf(), kind: e.kind(), words: e.to_string() }
}

fn make_dir(dir: &Path) -> io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir)
}

fn read_file(path: &Path) -> Result<Vec<u8>, AuditError> {
    match fs::read(path) {
        Ok(b) => Ok(b),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(io_err(path, e)),
    }
}

/// Cuts a torn last line (no line break: a write cut by a crash) off `path`; returns the file's length after.
fn cut_torn_tail(path: &Path) -> Result<u64, AuditError> {
    let bytes = read_file(path)?;
    if bytes.is_empty() || bytes.ends_with(b"\n") {
        return Ok(bytes.len() as u64);
    }
    let keep = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let cut = OpenOptions::new().write(true).open(path).and_then(|f| {
        f.set_len(keep as u64)?;
        f.sync_all()
    });
    if let Err(e) = cut {
        log::error!(
            "admin audit: {} ends in a line cut by a crash ({} bytes) and cannot be shortened ({e}); \
             remove those bytes (append-only attribute: chattr -a) and restart",
            path.display(),
            bytes.len() - keep
        );
        return Err(io_err(path, e));
    }
    log::warn!(
        "admin audit: {} ended in a line cut by a crash; its {} bytes were never acknowledged and are dropped",
        path.display(),
        bytes.len() - keep
    );
    Ok(keep as u64)
}

struct Line<'a> {
    bytes: &'a [u8],
    /// The file's last piece, without a line break.
    torn: bool,
}

/// A file's lines (index, line), skipping empty lines.
fn split_lines(bytes: &[u8]) -> impl Iterator<Item = (usize, Line<'_>)> {
    let ends_whole = bytes.is_empty() || bytes.ends_with(b"\n");
    let body = if ends_whole && !bytes.is_empty() { &bytes[..bytes.len() - 1] } else { bytes };
    let count = if bytes.is_empty() { 0 } else { body.split(|&b| b == b'\n').count() };
    body.split(|&b| b == b'\n')
        .enumerate()
        .take(count)
        .map(move |(i, l)| (i, Line { bytes: l, torn: !ends_whole && i + 1 == count }))
        .filter(|(_, l)| !l.bytes.is_empty())
}

/// A file's rows, oldest first; lines that do not read (the check names them) are left out.
fn read_rows(path: &Path) -> Result<Vec<AuditRow>, AuditError> {
    let bytes = read_file(path)?;
    Ok(split_lines(&bytes).filter(|(_, l)| !l.torn).filter_map(|(_, l)| parse_line(l.bytes).map(|(r, _)| r)).collect())
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex32(s: &str) -> Option<[u8; 32]> {
    let b = s.as_bytes();
    if b.len() != 64 || !b.iter().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(c)) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(out)
}

// Civil dates (H. Hinnant's algorithms), UTC.

fn civil(day: i64) -> (i64, u32, u32) {
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn month_of(ms: u64) -> Month {
    let (y, m, _) = civil((ms / DAY_MS) as i64);
    (y, m)
}

fn month_index((y, m): Month) -> i64 {
    y * 12 + i64::from(m) - 1
}

/// `2026-12-20T14:03:11.123Z`.
fn time_words(ms: u64) -> String {
    let (y, mo, d) = civil((ms / DAY_MS) as i64);
    let in_day = ms % DAY_MS;
    let (h, mi, s, milli) = (in_day / 3_600_000, in_day / 60_000 % 60, in_day / 1000 % 60, in_day % 1000);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{milli:03}Z")
}

fn parse_time(t: &str) -> Option<u64> {
    let b = t.as_bytes();
    let shape = b.len() == 24
        && b[4] == b'-'
        && b[7] == b'-'
        && b[10] == b'T'
        && b[13] == b':'
        && b[16] == b':'
        && b[19] == b'.'
        && b[23] == b'Z';
    if !shape {
        return None;
    }
    let n = |r: std::ops::Range<usize>| -> Option<u64> {
        let s = &t[r];
        s.bytes().all(|c| c.is_ascii_digit()).then(|| s.parse().ok()).flatten()
    };
    let (y, mo, d) = (n(0..4)?, n(5..7)? as u32, n(8..10)? as u32);
    let (h, mi, s, milli) = (n(11..13)?, n(14..16)?, n(17..19)?, n(20..23)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || s > 59 {
        return None;
    }
    let day = u64::try_from(days_from_civil(y as i64, mo, d)).ok()?;
    (civil(day as i64) == (y as i64, mo, d)).then_some(day * DAY_MS + h * 3_600_000 + mi * 60_000 + s * 1000 + milli)
}

/// A JSON object written key by key, in order.
struct Obj(String);

impl Obj {
    fn new() -> Obj {
        Obj(String::from("{"))
    }

    fn raw(&mut self, k: &str, v: &str) -> &mut Obj {
        if self.0.len() > 1 {
            self.0.push(',');
        }
        self.0.push_str(&serde_json::to_string(k).expect("a string"));
        self.0.push(':');
        self.0.push_str(v);
        self
    }

    fn str(&mut self, k: &str, v: &str) -> &mut Obj {
        let v = serde_json::to_string(v).expect("a string");
        self.raw(k, &v)
    }

    fn num(&mut self, k: &str, v: u64) -> &mut Obj {
        self.raw(k, &v.to_string())
    }

    fn done(&mut self) -> String {
        let mut s = std::mem::take(&mut self.0);
        s.push('}');
        s
    }
}

/// The line of `row` (no line break), chained to `prev`.
fn line_json(r: &AuditRow, prev: &[u8; 32]) -> String {
    let mut o = Obj::new();
    o.num("v", u64::from(AUDIT_VERSION)).num("seq", r.seq).str("time", &time_words(r.time_ms));
    let actor = match &r.actor {
        Actor::Local { uid, user } => {
            Obj::new().str("via", "local").num("uid", u64::from(*uid)).str("user", user).done()
        }
        Actor::Key { key, note } => Obj::new().str("via", "key").str("key", &hex(key)).str("note", note).done(),
        Actor::Server => Obj::new().str("via", "server").done(),
    };
    o.raw("actor", &actor).str("act", r.act.word());
    if let Some(t) = &r.target {
        let mut to = Obj::new();
        match t.who {
            Target::Key(k) => {
                to.str("key", &hex(&k));
            }
            Target::Conn { conn, since_ms } => {
                to.num("conn", conn).num("since_ms", since_ms);
            }
        }
        if let Some(fp) = &t.fp {
            to.str("fp", fp);
        }
        if let Some(name) = &t.name {
            to.str("name", name);
        }
        o.raw("target", &to.done());
    }
    if let Some(s) = r.scope {
        o.str("scope", s.word());
    }
    if let Some(f) = r.for_secs {
        o.num("for_secs", u64::from(f));
    }
    if let Some(reason) = &r.reason {
        o.str("category", reason.category.word()).str("reason", &reason.text);
    }
    if let Some(n) = &r.note {
        o.str("note", n);
    }
    if let Some(c) = r.case {
        o.num("case", u64::from(c));
    }
    if let Some(u) = r.undo_of {
        o.num("undo_of", u);
    }
    if let Some(u) = r.undo_until_ms {
        o.str("undo_until", &time_words(u));
    }
    o.num("affected", u64::from(r.affected)).str("prev", &hex(prev));
    o.done()
}

/// A line read back: the row (`undone_by` None) and its `prev`.
fn parse_line(raw: &[u8]) -> Option<(AuditRow, [u8; 32])> {
    use serde_json::Value;
    let v: Value = serde_json::from_slice(raw).ok()?;
    let o = v.as_object()?;
    if o.get("v")?.as_u64()? != u64::from(AUDIT_VERSION) {
        return None;
    }
    let s = |o: &serde_json::Map<String, Value>, k: &str| o.get(k).and_then(Value::as_str).map(str::to_string);
    let num = |o: &serde_json::Map<String, Value>, k: &str| o.get(k).and_then(Value::as_u64);
    let u32_of = |o: &serde_json::Map<String, Value>, k: &str| -> Option<Option<u32>> {
        match o.get(k) {
            None => Some(None),
            Some(v) => Some(Some(u32::try_from(v.as_u64()?).ok()?)),
        }
    };
    let a = o.get("actor")?.as_object()?;
    let actor = match a.get("via")?.as_str()? {
        "local" => Actor::Local { uid: u32::try_from(num(a, "uid")?).ok()?, user: s(a, "user")? },
        "key" => Actor::Key { key: unhex32(a.get("key")?.as_str()?)?, note: s(a, "note")? },
        "server" => Actor::Server,
        _ => return None,
    };
    let target = match o.get("target") {
        None => None,
        Some(t) => {
            let t = t.as_object()?;
            let who = match t.get("key") {
                Some(k) => Target::Key(unhex32(k.as_str()?)?),
                None => Target::Conn { conn: num(t, "conn")?, since_ms: num(t, "since_ms")? },
            };
            Some(AuditTarget { who, fp: s(t, "fp"), name: s(t, "name") })
        }
    };
    let reason = match (o.get("category"), o.get("reason")) {
        (None, None) => None,
        (Some(c), Some(t)) => {
            Some(Reason { category: Category::from_word(c.as_str()?)?, text: t.as_str()?.to_string() })
        }
        _ => return None,
    };
    let opt_time = |k: &str| -> Option<Option<u64>> {
        match o.get(k) {
            None => Some(None),
            Some(v) => Some(Some(parse_time(v.as_str()?)?)),
        }
    };
    let row = AuditRow {
        seq: num(o, "seq")?,
        time_ms: parse_time(o.get("time")?.as_str()?)?,
        actor,
        act: Act::from_word(o.get("act")?.as_str()?)?,
        target,
        scope: match o.get("scope") {
            None => None,
            Some(v) => Some(Scope::from_word(v.as_str()?)?),
        },
        for_secs: u32_of(o, "for_secs")?,
        reason,
        note: match o.get("note") {
            None => None,
            Some(v) => Some(v.as_str()?.to_string()),
        },
        case: u32_of(o, "case")?,
        undo_of: match o.get("undo_of") {
            None => None,
            Some(v) => Some(v.as_u64()?),
        },
        undo_until_ms: opt_time("undo_until")?,
        affected: u16::try_from(num(o, "affected")?).ok()?,
        undone_by: None,
    };
    let prev = unhex32(o.get("prev")?.as_str()?)?;
    Some((row, prev))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEC: u64 = 1_797_724_800_000; // 2026-12-20T00:00:00Z
    const NOV: u64 = DEC - 30 * DAY_MS; // 2026-11-20
    const JAN: u64 = DEC + 20 * DAY_MS; // 2027-01-09

    /// A fresh folder beside the test binary (never /tmp); left for the build folder's own cleaning.
    fn dir(name: &str) -> PathBuf {
        let exe = std::env::current_exe().expect("test binary");
        let d = exe.parent().and_then(Path::parent).expect("target folder").join("audit-tests");
        let d = d.join(format!("{name}-{}-{}", std::process::id(), now_ms()));
        fs::create_dir_all(&d).expect("test folder");
        d
    }

    fn row(time_ms: u64, act: Act) -> AuditRow {
        AuditRow {
            seq: 0,
            time_ms,
            actor: Actor::Local { uid: 1001, user: "op".into() },
            act,
            target: Some(AuditTarget {
                who: Target::Key([7; 32]),
                fp: Some("0123-4567-89ab-cdef".into()),
                name: Some("Racer".into()),
            }),
            scope: Some(Scope::Server),
            for_secs: Some(604_800),
            reason: Some(Reason {
                category: Category::Cheating, text: "impossible lap \"Docks\" — 3 reports".into()
            }),
            note: None,
            case: Some(7),
            undo_of: None,
            undo_until_ms: Some(time_ms + 600_000),
            affected: 1,
            undone_by: Some(99), // never written
        }
    }

    fn fill(log: &mut AuditLog, n: u64, t: u64) {
        for i in 0..n {
            log.append(row(t + i * 1000, Act::Ban)).expect("append");
        }
    }

    fn lines(p: &Path) -> Vec<String> {
        fs::read_to_string(p).unwrap().lines().map(str::to_string).collect()
    }

    fn write_lines(p: &Path, l: &[String]) {
        fs::write(p, l.iter().map(|s| format!("{s}\n")).collect::<String>()).unwrap();
    }

    fn ok(v: &Verified, to: u64) {
        assert_eq!(v.check.broken_at, None, "{:?}", v.problem);
        assert_eq!(v.check.checked_to, to);
    }

    #[test]
    fn a_line_reads_back_as_it_was_written() {
        let mut r = row(DEC + 123, Act::Undo);
        r.seq = 42;
        r.undone_by = None;
        r.undo_of = Some(40);
        r.note = Some("note with a \\ and a tab-free line".into());
        r.actor = Actor::Key { key: [3; 32], note: "laptop of the event lead".into() };
        let line = line_json(&r, &[9; 32]);
        assert!(!line.contains('\n'));
        assert!(line.starts_with(r#"{"v":1,"seq":42,"time":"2026-12-20T00:00:00.123Z","actor":{"via":"key","#));
        assert_eq!(parse_line(line.as_bytes()), Some((r.clone(), [9; 32])));
        let mut c = r;
        c.target = Some(AuditTarget { who: Target::Conn { conn: 12, since_ms: 5 }, fp: None, name: None });
        c.actor = Actor::Server;
        c.reason = None;
        c.scope = None;
        c.for_secs = None;
        c.undo_until_ms = None;
        assert_eq!(parse_line(line_json(&c, &GENESIS).as_bytes()), Some((c, GENESIS)));
        assert_eq!(parse_line(b"{\"v\":2}"), None);
    }

    #[test]
    fn times_are_utc_and_exact() {
        for ms in [0, DEC, DEC + 86_399_999, 951_782_400_000 /* 2000-02-29 */, 4_102_444_799_999] {
            assert_eq!(parse_time(&time_words(ms)), Some(ms), "{}", time_words(ms));
        }
        assert_eq!(time_words(DEC), "2026-12-20T00:00:00.000Z");
        assert_eq!(parse_time("2026-02-30T00:00:00.000Z"), None);
        assert_eq!(month_of(DEC), (2026, 12));
        assert_eq!(month_of(JAN), (2027, 1));
    }

    #[test]
    fn the_chain_runs_on_after_a_restart_and_verifies() {
        let d = dir("restart");
        let base = d.join("admin-audit.jsonl");
        let mut log = AuditLog::open(&base).unwrap();
        assert_eq!(log.head(), None);
        assert_eq!(log.next_seq(), 1);
        fill(&mut log, 5, DEC);
        let head = log.head().unwrap();
        drop(log);
        let mut log = AuditLog::open(&base).unwrap();
        assert_eq!(log.head(), Some(head));
        assert_eq!(log.anchors_written().first(), Some(&head), "the start anchor");
        let r = log.append(row(DEC + 10_000, Act::Kick)).unwrap();
        assert_eq!((r.seq, r.undone_by), (6, None));
        let seg = d.join("admin-audit-2026-12.jsonl");
        assert_eq!(log.segments(), vec![seg.clone()]);
        let l = lines(&seg);
        assert!(l[0].ends_with(&format!(r#""prev":"{}"}}"#, "0".repeat(64))));
        assert!(l[5].ends_with(&format!(r#""prev":"{}"}}"#, hex(&head.hash))));
        ok(&log.verify(&[], DEC), 6);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&seg).unwrap().permissions().mode() & 0o777, 0o600);
        }
    }

    #[test]
    fn a_new_folder_is_owner_only() {
        let d = dir("folder").join("state").join("deeper");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 1, DEC);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(fs::metadata(&d).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn an_edited_line_is_found() {
        let d = dir("edited");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 6, DEC);
        let seg = &log.segments()[0];
        let mut l = lines(seg);
        l[2] = l[2].replace("impossible lap", "possible lap");
        write_lines(seg, &l);
        let v = log.verify(&[], DEC);
        assert_eq!((v.check.broken_at, v.check.checked_to), (Some(4), 3), "the line after the edit does not follow");
        // An anchor on the edited line names the line itself.
        let anchor = Anchor { seq: 3, hash: sha(lines(seg)[2].replace("possible lap", "impossible lap").as_bytes()) };
        let v = log.verify(&[anchor], DEC);
        assert_eq!(v.check.broken_at, Some(3), "{:?}", v.problem);
        // The newest line edited: only an anchor finds it.
        let mut l = lines(seg);
        let last = l[5].clone();
        l[2] = l[2].replace("possible lap", "impossible lap");
        l[5] = last.replace("Racer", "Racor");
        write_lines(seg, &l);
        ok(&log.verify(&[], DEC), 6);
        let v = log.verify(&[Anchor { seq: 6, hash: sha(last.as_bytes()) }], DEC);
        assert_eq!(v.check.broken_at, Some(6));
    }

    #[test]
    fn a_removed_or_moved_line_is_found() {
        let d = dir("removed");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 6, DEC);
        let seg = log.segments()[0].clone();
        let good = lines(&seg);
        let mut l = good.clone();
        l.remove(2);
        write_lines(&seg, &l);
        let v = log.verify(&[], DEC);
        assert_eq!((v.check.broken_at, v.check.checked_to), (Some(3), 2), "{:?}", v.problem);
        let mut l = good.clone();
        l.swap(2, 3);
        write_lines(&seg, &l);
        assert_eq!(log.verify(&[], DEC).check.broken_at, Some(3));
        // Lines removed from the end: the journal's anchor is past the log's end.
        let head = log.head().unwrap();
        write_lines(&seg, &good[..4]);
        assert_eq!(log.verify(&[], DEC).check.broken_at, None, "the chain alone cannot tell");
        let v = log.verify(&[head], DEC);
        assert_eq!((v.check.broken_at, v.check.checked_to), (Some(5), 4), "{:?}", v.problem);
        // The whole log replaced with a new one.
        write_lines(&seg, &good[..1]);
        let mut l = good[..1].to_vec();
        l[0] = l[0].replace("Racer", "Other");
        write_lines(&seg, &l);
        assert_eq!(log.verify(&[Anchor { seq: 1, hash: sha(good[0].as_bytes()) }], DEC).check.broken_at, Some(1));
        // A first line that claims to start a chain but does not.
        let mut l = good.clone();
        l[0] = l[0].replace(&"0".repeat(64), &"1".repeat(64));
        write_lines(&seg, &l);
        assert_eq!(log.verify(&[], DEC).check.broken_at, Some(1));
        // Garbage in the middle.
        let mut l = good;
        l[3] = "not json".into();
        write_lines(&seg, &l);
        let v = log.verify(&[], DEC);
        assert_eq!((v.check.broken_at, v.check.checked_to), (Some(4), 3));
    }

    #[test]
    fn months_get_their_own_file_and_the_chain_crosses_them() {
        let d = dir("months");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 2, NOV);
        let nov_head = log.head().unwrap();
        fill(&mut log, 2, DEC);
        fill(&mut log, 2, JAN);
        // A clock that goes back never writes to an older month's file.
        log.append(row(NOV + 5000, Act::Mute)).unwrap();
        let segs = log.segments();
        let names: Vec<_> = segs.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["admin-audit-2026-11.jsonl", "admin-audit-2026-12.jsonl", "admin-audit-2027-01.jsonl"]);
        assert_eq!(lines(&segs[2]).len(), 3);
        assert!(lines(&segs[1])[0].ends_with(&format!(r#""prev":"{}"}}"#, hex(&nov_head.hash))));
        ok(&log.verify(&[], JAN), 7);
        let head = log.head().unwrap();
        drop(log);
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        assert_eq!(log.head(), Some(head), "the head is found in the newest file");
        // Retention removes the oldest file; the newer ones still verify, starting at their first line.
        assert_eq!(log.prune(0, JAN).unwrap(), Vec::<PathBuf>::new());
        assert_eq!(log.prune(2, JAN).unwrap(), vec![segs[0].clone()]);
        let v = log.verify(&[], JAN);
        ok(&v, 7);
        assert_eq!(v.first_seq, Some(3));
        // The newest file always stays.
        assert_eq!(log.prune(1, JAN + 400 * DAY_MS).unwrap(), vec![segs[1].clone()]);
        assert_eq!(log.segments(), vec![segs[2].clone()]);
        ok(&log.verify(&[], JAN), 7);
        // A month removed from the middle breaks the chain.
        let d = dir("months-gap");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 2, NOV);
        fill(&mut log, 2, DEC);
        fill(&mut log, 2, JAN);
        fs::rename(&log.segments()[1], d.join("elsewhere")).unwrap();
        assert_eq!(log.verify(&[], JAN).check.broken_at, Some(3));
    }

    #[test]
    fn retention_prunes_at_the_start_and_every_day_and_the_chain_still_verifies() {
        let d = dir("retain");
        let base = d.join("admin-audit.jsonl");
        let mut log = AuditLog::open(&base).unwrap();
        fill(&mut log, 2, NOV);
        fill(&mut log, 2, DEC);
        fill(&mut log, 2, JAN);
        drop(log);
        // The start with 2 months kept: November's file goes, the rest verifies from its first line.
        let mut log = AuditLog::open(&base).unwrap().with_retain(2, JAN);
        let names = |l: &AuditLog| -> Vec<String> {
            l.segments().iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
        };
        assert_eq!(names(&log), ["admin-audit-2026-12.jsonl", "admin-audit-2027-01.jsonl"]);
        let v = log.verify(&[], JAN);
        ok(&v, 6);
        assert_eq!(v.first_seq, Some(3));
        // The log goes on appending and anchoring after a prune.
        log.append(row(JAN + 1000, Act::Mute)).unwrap();
        ok(&log.verify(&[], JAN), 7);
        // Tampering inside the kept files is still found, and so are lines cut off the end.
        let kept = log.segments()[1].clone();
        let mut l = lines(&kept);
        l[0] = l[0].replace("Racer", "Other");
        write_lines(&kept, &l);
        assert!(log.verify(&[], JAN).check.broken_at.is_some());
        // The daily tick prunes again once the window has moved on.
        let d2 = dir("retain-daily");
        let base2 = d2.join("admin-audit.jsonl");
        let mut log = AuditLog::open(&base2).unwrap();
        fill(&mut log, 2, NOV);
        fill(&mut log, 2, DEC);
        fill(&mut log, 2, JAN);
        let mut log = log.with_retain(3, JAN);
        assert_eq!(names(&log).len(), 3, "three months are kept");
        // The same day again: nothing to do; the next month's day: November is out of the window.
        log.tick(JAN + 1000);
        assert_eq!(names(&log).len(), 3);
        log.tick(JAN + 40 * DAY_MS);
        assert_eq!(names(&log), ["admin-audit-2026-12.jsonl", "admin-audit-2027-01.jsonl"]);
        ok(&log.verify(&[], JAN + 40 * DAY_MS), 6);
        // 0 keeps everything, whatever the day.
        let d3 = dir("retain-zero");
        let base3 = d3.join("admin-audit.jsonl");
        let mut log = AuditLog::open(&base3).unwrap();
        fill(&mut log, 1, NOV);
        fill(&mut log, 1, JAN);
        let mut log = log.with_retain(0, JAN + 900 * DAY_MS);
        log.tick(JAN + 1000 * DAY_MS);
        assert_eq!(names(&log).len(), 2);
    }

    #[test]
    fn a_failed_write_changes_nothing_and_the_next_one_follows() {
        let d = dir("full");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 3, DEC);
        let seg = log.segments()[0].clone();
        let before = fs::read(&seg).unwrap();
        log.fault = Some(40);
        let e = log.append(row(DEC + 9000, Act::Kick)).unwrap_err();
        assert!(matches!(e, AuditError::Io { kind: io::ErrorKind::StorageFull, .. }), "{e}");
        assert!(log.failing());
        assert_eq!(fs::read(&seg).unwrap(), before, "the half line is cut back");
        assert_eq!(log.next_seq(), 4);
        let r = log.append(row(DEC + 9500, Act::Kick)).unwrap();
        assert_eq!(r.seq, 4);
        assert!(!log.failing());
        ok(&log.verify(&[], DEC), 4);
        // A fault whose cut-back also fails (the half line stays): the next write cuts it first.
        log.fault = Some(25);
        assert!(log.append(row(DEC + 9600, Act::Kick)).is_err());
        let mut f = OpenOptions::new().append(true).open(&seg).unwrap();
        f.write_all(b"{\"v\":1,\"seq\":5,\"ti").unwrap();
        drop(f);
        assert_eq!(log.append(row(DEC + 9700, Act::Kick)).unwrap().seq, 5);
        ok(&log.verify(&[], DEC), 5);
        assert_eq!(MemoryAudit { fail: true, ..Default::default() }.append(row(DEC, Act::Kick)).is_err(), true);
    }

    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_made_refuses() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return; // root writes anyway
        }
        let d = dir("readonly");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 2, DEC);
        fs::set_permissions(&d, fs::Permissions::from_mode(0o500)).unwrap();
        let e = log.append(row(JAN, Act::Ban));
        fs::set_permissions(&d, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(e, Err(AuditError::Io { kind: io::ErrorKind::PermissionDenied, .. })), "{e:?}");
        assert!(log.failing());
        assert_eq!(log.segments().len(), 1);
        assert_eq!(log.append(row(JAN, Act::Ban)).unwrap().seq, 3);
        ok(&log.verify(&[], JAN), 3);
    }

    #[test]
    fn a_torn_last_line_is_cut_off_when_the_log_opens() {
        let d = dir("torn");
        let base = d.join("admin-audit.jsonl");
        let mut log = AuditLog::open(&base).unwrap();
        fill(&mut log, 3, DEC);
        let seg = log.segments()[0].clone();
        let whole = fs::read(&seg).unwrap();
        let mut f = OpenOptions::new().append(true).open(&seg).unwrap();
        f.write_all(&line_json(&row(DEC + 5000, Act::Ban), &log.head().unwrap().hash).as_bytes()[..60]).unwrap();
        drop(f);
        let v = log.verify(&[], DEC);
        assert_eq!((v.check.broken_at, v.check.checked_to), (Some(4), 3), "a check sees the cut line");
        drop(log);
        let mut log = AuditLog::open(&base).unwrap();
        assert_eq!(fs::read(&seg).unwrap(), whole);
        assert_eq!(log.next_seq(), 4);
        log.append(row(DEC + 6000, Act::Ban)).unwrap();
        ok(&log.verify(&[], DEC), 4);
        // A last line that is whole but does not read stops the log from opening.
        let mut f = OpenOptions::new().append(true).open(&seg).unwrap();
        f.write_all(b"garbage\n").unwrap();
        drop(f);
        assert!(matches!(AuditLog::open(&base), Err(AuditError::BadLine { line: 5, .. })));
    }

    #[test]
    fn pages_find_and_undone_by() {
        let d = dir("pages");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 2, NOV);
        let mut other = row(DEC, Act::Mute);
        other.target = Some(AuditTarget { who: Target::Key([8; 32]), fp: None, name: None });
        log.append(other).unwrap(); // 3
        fill(&mut log, 1, DEC + 1000); // 4
        let mut undo = row(JAN, Act::Undo);
        undo.undo_of = Some(2);
        log.append(undo).unwrap(); // 5, in the next month's file
        let p = log.page(None, 3, None).unwrap();
        assert_eq!(p.iter().map(|r| r.seq).collect::<Vec<_>>(), [5, 4, 3]);
        let p = log.page(Some(4), 20, Some(&[7; 32])).unwrap();
        assert_eq!(p.iter().map(|r| (r.seq, r.undone_by)).collect::<Vec<_>>(), [(2, Some(5)), (1, None)]);
        assert_eq!(log.find(2).unwrap().unwrap().undone_by, Some(5));
        assert_eq!(log.find(9).unwrap(), None);
        let all = log.all().unwrap();
        assert_eq!(all.iter().map(|r| r.seq).collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        assert_eq!(all[1].undone_by, Some(5));
        let mut m = MemoryAudit::default();
        for r in &all {
            m.append(r.clone()).unwrap();
        }
        assert_eq!(m.page(Some(4), 20, Some(&[7; 32])).unwrap(), log.page(Some(4), 20, Some(&[7; 32])).unwrap());
    }

    #[test]
    fn anchors_go_to_the_journal_and_read_back() {
        let d = dir("anchors");
        let mut log = AuditLog::open(&d.join("admin-audit.jsonl")).unwrap();
        fill(&mut log, 1, DEC); // the day's first line
        fill(&mut log, 99, DEC + 1000); // seq 100
        let seqs: Vec<u64> = log.anchors_written().iter().map(|a| a.seq).collect();
        assert_eq!(seqs, [1, 100]);
        log.tick(DEC + 2000);
        assert_eq!(log.anchors_written().len(), 2, "once a day");
        log.tick(DEC + DAY_MS);
        assert_eq!(log.anchors_written().last(), log.head().as_ref());
        let journal: String = log
            .anchors_written()
            .iter()
            .map(|a| {
                format!("Dec 20 14:03:11 host ob-server[812]: [INFO ob_server::admin::audit] {}\n", a.journal_line())
            })
            .collect::<String>()
            + "Dec 20 14:03:12 host ob-server[812]: something else\n";
        assert_eq!(Anchor::parse_all(&journal), log.anchors_written());
        assert_eq!(Anchor::parse("admin audit head 5 zz"), None);
        let v = log.verify(&Anchor::parse_all(&journal), DEC);
        ok(&v, 100);
        assert_eq!(v.anchors_checked, 2, "seq 1 and seq 100 (twice)");
    }
}
