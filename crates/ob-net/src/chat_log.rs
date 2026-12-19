//! The chat log a player may keep (#757): one text file a session, written only when the player switched
//! "Keep chat log" on (off by default; `Settings::chat_log`). Nothing is created while it is off, not even the folder.
//!
//! What is written is what the room's chat box showed: the time, who spoke and the line, join and leave lines too, after
//! the same cleaning every remote text gets (no control character, no `^`, nothing the native font does not draw). A
//! line is cut at [`LINE_MAX`] characters. The server keeps no chat line (docs/developing/room-protocol.md, Chat); this
//! file is on the player's own machine only.

use std::io::Write;
use std::path::{Path, PathBuf};

/// The most characters of one logged line (the chat line, 120, a name, 24, and the time).
pub const LINE_MAX: usize = 180;

/// A session's log, created when its first line comes.
#[derive(Debug)]
pub struct ChatLog {
    dir: PathBuf,
    started: u64,
    file: Option<std::fs::File>,
    failed: bool,
}

impl ChatLog {
    /// The folder the logs of the settings' identity go to: `chat-logs` beside the identity file.
    pub fn dir_for(identity: &Path) -> PathBuf {
        identity.with_file_name("chat-logs")
    }

    /// A log that writes into `dir`; `unix` names the file (the session's start).
    pub fn new(dir: PathBuf, unix: u64) -> ChatLog {
        ChatLog { dir, started: unix, file: None, failed: false }
    }

    /// The file this session's log is, once written.
    pub fn path(&self) -> PathBuf {
        self.dir.join(format!("chat-{}.txt", self.started))
    }

    /// Adds a line at `unix` seconds. Returns false when the file cannot be written (once: later lines are dropped).
    pub fn add(&mut self, unix: u64, who: &str, text: &str) -> bool {
        if self.failed {
            return false;
        }
        if self.file.is_none() {
            let made = std::fs::create_dir_all(&self.dir)
                .and_then(|_| std::fs::OpenOptions::new().create(true).append(true).open(self.path()));
            match made {
                Ok(f) => self.file = Some(f),
                Err(_) => {
                    self.failed = true;
                    return false;
                }
            }
        }
        let line = format_line(unix, who, text);
        let ok = self.file.as_mut().is_some_and(|f| writeln!(f, "{line}").is_ok());
        if !ok {
            self.failed = true;
        }
        ok
    }
}

/// `HH:MM:SS Name: text` (UTC), cleaned. A line with no speaker (a join, a leave) has an empty `who`.
pub fn format_line(unix: u64, who: &str, text: &str) -> String {
    let clean = |s: &str| -> String {
        s.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|&c| ob_net_proto::remote_glyph(c)).collect()
    };
    let s = unix % 86_400;
    let who = clean(who);
    let text = clean(text);
    let body = if who.is_empty() { text } else { format!("{who}: {text}") };
    let line = format!("{:02}:{:02}:{:02} {body}", s / 3600, s / 60 % 60, s % 60);
    line.chars().take(LINE_MAX).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("ob-chatlog-{tag}-{}", std::process::id()))
    }

    #[test]
    fn a_line_is_clean_and_timed() {
        assert_eq!(format_line(3_661, "Ann", "hi there"), "01:01:01 Ann: hi there");
        assert_eq!(format_line(0, "", "Ann joined"), "00:00:00 Ann joined");
        // Control characters, the native line break and glyphs the font lacks never reach the file.
        let l = format_line(0, "A\u{1b}[31mnn", "a^b\u{7}c\nd\u{202e}e");
        assert_eq!(l, "00:00:00 A[31mnn: abc de");
        assert!(format_line(0, "Ann", &"x".repeat(1000)).chars().count() <= LINE_MAX);
    }

    #[test]
    fn nothing_is_made_until_a_line_comes_and_lines_append() {
        let d = dir("w");
        let _ = std::fs::remove_dir_all(&d);
        let mut log = ChatLog::new(d.join("chat-logs"), 77);
        assert!(!d.exists(), "no folder before the first line");
        assert!(log.add(5, "Ann", "one") && log.add(6, "Bo", "two"));
        let text = std::fs::read_to_string(log.path()).unwrap();
        assert_eq!(text, "00:00:05 Ann: one\n00:00:06 Bo: two\n");
        assert_eq!(log.path().file_name().unwrap(), "chat-77.txt");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_unwritable_place_is_one_failure_not_a_crash() {
        let d = dir("f");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let blocker = d.join("file");
        std::fs::write(&blocker, "x").unwrap();
        let mut log = ChatLog::new(blocker.join("sub"), 1);
        assert!(!log.add(0, "a", "b") && !log.add(0, "a", "b"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
