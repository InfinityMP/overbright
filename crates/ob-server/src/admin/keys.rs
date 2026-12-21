//! The operator keys file of the admin protocol's key way (#1079, docs/developing/admin-protocol.md "Operator keys over
//! the game's port"): `admin-keys = FILE`, written by the operator, never by the server.
//!
//! ```text
//! # PUBLIC KEY (ed25519, 64 hex)                                       ROLE      [until=YYYY-MM-DD]  NOTE
//! ed25519:3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29 moderate  until=2027-06-30   laptop of the lead
//! ```
//!
//! - One key a line: the full 32-byte public key (never a fingerprint: 64 bits are a pseudonym, not an authorisation),
//!   the role `watch` or `moderate` (owner is the local socket's only), an optional last day (UTC) it holds, a note.
//!   Empty lines and lines starting with `#` are skipped. At most [`limits::MAX_KEYS`] keys, each once.
//! - A line that does not read names its number, and the whole file is refused: at the start that stops the server;
//!   on a reload the last good list stays in force ([`KeyFile::poll`]).

use ob_net_proto::admin::*;
use std::path::{Path, PathBuf};

/// One operator key in force (or ended by its `until=`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OperatorKey {
    pub key: [u8; 32],
    pub role: Role,
    /// The last day it holds, days since 1970-01-01 (UTC).
    pub until_day: Option<u32>,
    pub note: String,
    /// Its line in the file, from 1.
    pub line: u32,
}

impl OperatorKey {
    /// Whether the key holds at `unix_ms`.
    pub fn in_force(&self, unix_ms: u64) -> bool {
        self.until_day.is_none_or(|d| unix_ms / 86_400_000 <= u64::from(d))
    }
}

/// Days since 1970-01-01 of a proleptic Gregorian date (H. Hinnant's `days_from_civil`).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `YYYY-MM-DD` as days since 1970-01-01, a real date from 1970 on.
pub fn parse_day(s: &str) -> Option<u32> {
    let mut it = s.split('-');
    let (y, m, d) = (it.next()?, it.next()?, it.next()?);
    if it.next().is_some() || y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    let (y, m, d): (i64, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1..=12).contains(&m) || d == 0 {
        return None;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let len = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][(m - 1) as usize];
    if d > len {
        return None;
    }
    u32::try_from(days_from_civil(y, m, d)).ok()
}

fn hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// The keys of a keys file's text, or what is wrong (`line N: …`).
pub fn parse(text: &str) -> Result<Vec<OperatorKey>, String> {
    let mut out: Vec<OperatorKey> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let n = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let bad = |w: &str| Err(format!("line {n}: {w}"));
        let mut words = line.split_whitespace();
        let Some(key) = words.next().and_then(|k| k.strip_prefix("ed25519:")).and_then(hex32) else {
            return bad("a key line starts with ed25519: and the key's 64 hex digits");
        };
        let role = match words.next() {
            Some("watch") => Role::Watch,
            Some("moderate") => Role::Moderate,
            Some("owner") => return bad("owner is the local socket's role only; a key is watch or moderate"),
            _ => return bad("the role after the key is watch or moderate"),
        };
        let mut rest: Vec<&str> = words.collect();
        let mut until_day = None;
        if let Some(u) = rest.first().and_then(|w| w.strip_prefix("until=")) {
            match parse_day(u) {
                Some(d) => until_day = Some(d),
                None => return bad("until= takes a date, YYYY-MM-DD"),
            }
            rest.remove(0);
        }
        let note = admin_text_clean(&rest.join(" "), limits::KEY_NOTE_CHARS);
        if out.iter().any(|k| k.key == key) {
            return bad("this key is on an earlier line too");
        }
        if out.len() >= limits::MAX_KEYS {
            return bad(&format!("at most {} keys", limits::MAX_KEYS));
        }
        out.push(OperatorKey { key, role, until_day, note, line: n });
    }
    Ok(out)
}

/// The keys file as the server last read it: looked at every quarter second, taken again when its bytes changed.
#[derive(Debug)]
pub struct KeyFile {
    pub path: PathBuf,
    seen: Option<Vec<u8>>,
    pub keys: Vec<OperatorKey>,
    /// The last read failed (the health warning `AdminKeysUnreadable`; the last good list holds).
    pub failing: bool,
}

impl KeyFile {
    /// The file read at the start: one that does not read stops the start.
    pub fn open(path: &Path) -> Result<KeyFile, String> {
        let bytes =
            std::fs::read(path).map_err(|e| format!("cannot read the admin keys file {}: {e}", path.display()))?;
        let text = String::from_utf8(bytes.clone()).map_err(|_| format!("{}: not UTF-8 text", path.display()))?;
        let keys = parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(KeyFile { path: path.to_path_buf(), seen: Some(bytes), keys, failing: false })
    }

    /// A file of these keys (tests).
    pub fn with_keys(path: &Path, keys: Vec<OperatorKey>) -> KeyFile {
        KeyFile { path: path.to_path_buf(), seen: None, keys, failing: false }
    }

    /// Reads the file again; Some(old keys) when the list changed. A file that does not read (or parse) keeps the
    /// last list and says so in the log once.
    pub fn poll(&mut self) -> Option<Vec<OperatorKey>> {
        let read = std::fs::read(&self.path);
        if let Ok(b) = &read {
            if self.seen.as_ref() == Some(b) {
                return None;
            }
        }
        let parsed = read.map_err(|e| format!("cannot read it: {e}")).and_then(|b| {
            let t = String::from_utf8(b.clone()).map_err(|_| "not UTF-8 text".to_string())?;
            Ok((b, parse(&t)?))
        });
        match parsed {
            Ok((b, keys)) => {
                self.seen = Some(b);
                self.failing = false;
                (keys != self.keys).then(|| std::mem::replace(&mut self.keys, keys))
            }
            Err(e) => {
                if !self.failing {
                    log::warn!("admin keys file {}: {e} (the last list stays in force)", self.path.display());
                }
                self.failing = true;
                // Read again next time, even when the bytes stay the same (a permission fixed).
                self.seen = None;
                None
            }
        }
    }

    /// The key's line in force at `unix_ms`.
    pub fn find(&self, key: &[u8; 32], unix_ms: u64) -> Option<&OperatorKey> {
        self.keys.iter().find(|k| &k.key == key && k.in_force(unix_ms))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const K1: &str = "3b6a27bcceb6a42d62a3a8d02a6f0d73653215771de243a63ac048a18b59da29";

    #[test]
    fn lines_read_with_role_until_and_note() {
        let t = format!(
            "# comment\n\ned25519:{K1} moderate until=2027-06-30   laptop of the lead\ned25519:{} watch\n",
            "ab".repeat(32)
        );
        let k = parse(&t).unwrap();
        assert_eq!(k.len(), 2);
        assert_eq!(k[0].role, Role::Moderate);
        assert_eq!(k[0].note, "laptop of the lead");
        assert_eq!(k[0].line, 3);
        assert_eq!(k[0].until_day, Some(days_from_civil(2027, 6, 30) as u32));
        assert_eq!(k[1].role, Role::Watch);
        assert_eq!(k[1].note, "");
        assert_eq!(k[1].until_day, None);
    }

    #[test]
    fn bad_lines_name_their_number() {
        for (t, w) in [
            (format!("ed25519:{K1} owner x"), "line 1: owner"),
            (format!("\ned25519:{K1} admin"), "line 2: the role"),
            ("0123-4567-89ab-cdef watch".to_string(), "line 1: a key line"),
            (format!("ed25519:{K1} watch until=2027-02-30"), "line 1: until="),
            (format!("ed25519:{K1} watch\ned25519:{K1} moderate"), "line 2: this key"),
        ] {
            let e = parse(&t).unwrap_err();
            assert!(e.starts_with(w), "{e}");
        }
        let many: String = (0..=limits::MAX_KEYS).map(|i| format!("ed25519:{:064x} watch\n", i + 1)).collect();
        assert!(parse(&many).unwrap_err().contains("at most"));
    }

    #[test]
    fn a_key_holds_through_its_last_day_utc() {
        let day = parse_day("2027-06-30").unwrap();
        let k = OperatorKey { key: [1; 32], role: Role::Watch, until_day: Some(day), note: String::new(), line: 1 };
        let ms = u64::from(day) * 86_400_000;
        assert!(k.in_force(ms));
        assert!(k.in_force(ms + 86_399_999));
        assert!(!k.in_force(ms + 86_400_000));
        assert_eq!(parse_day("1970-01-01"), Some(0));
        assert_eq!(parse_day("2000-03-01"), Some(11_017));
        assert!(parse_day("2024-02-29").is_some());
        assert_eq!(parse_day("2023-02-29"), None);
    }
}
