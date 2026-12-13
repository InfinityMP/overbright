//! What a test game that stopped with an error tells Studio: the crash message and the last lines of the game's log
//! (docs/modding/studio.md, "When the game stops"). The game's panic hook writes the message, the call stack and the
//! last events to the game's log file (`qol::crash`, `qol::log_file`: a linked test run keeps one); Studio reads the
//! end of the newest log the run wrote once the process has ended, so nothing waits on a game that is gone. A game
//! that ended normally (exit code 0) leaves no note. The notice offers the full log and a support file
//! (`game --support-file <mod>/.editor`).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

/// How much of the log's end is read (bytes).
const TAIL_BYTES: u64 = 64 * 1024;
/// How many lines the notice keeps.
pub const TAIL_LINES: usize = 14;
/// How long the support file command may run before it is given up.
pub const SUPPORT_TIMEOUT: Duration = Duration::from_secs(60);

/// A stopped test game's notice.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CrashNote {
    /// How the process ended ("exit status: 101", "signal: 11 (SIGSEGV)").
    pub exit: String,
    /// The panic message or the game's last error ("link test: a panic on purpose"); else empty.
    pub message: String,
    /// The log's last lines, the call stack left out.
    pub lines: Vec<String>,
    /// The game's log file the lines come from.
    pub log: Option<PathBuf>,
}

impl CrashNote {
    /// The one line for the status bar.
    pub fn status(&self) -> String {
        use crate::studio::words;
        if self.message.is_empty() { words::game_stopped_line(&words::game_ended_with(&self.exit)) } else { words::game_stopped_line(&self.message) }
    }
}

/// The message and the last lines of a log's text. The message is the last panic's (`[PANIC <thread>] at <file>:<line>:
/// <message>`), else the last error line's; the lines are the end of the log without the call stack's frames.
pub fn summarize(text: &str) -> (String, Vec<String>) {
    let mut message = String::new();
    let mut error = String::new();
    let mut kept: Vec<&str> = Vec::new();
    let mut in_stack = false;
    for line in text.lines() {
        // A line of the log starts with its seconds ("    1.234 [WARN x] …"); the continuation of a panic entry
        // (its call stack) does not.
        let stamped = line.split_whitespace().next().is_some_and(|w| w.parse::<f64>().is_ok());
        if stamped {
            in_stack = false;
        }
        let body = if stamped { line.trim_start().split_once(' ').map_or("", |x| x.1).trim_start() } else { line };
        if stamped && body.starts_with("[PANIC") {
            message = panic_message(body);
        } else if stamped && body.starts_with("[ERROR") {
            error = body.split_once("] ").map_or(body, |x| x.1).to_string();
        }
        if !stamped && body.trim_start().starts_with("backtrace:") {
            in_stack = true;
        }
        if in_stack {
            continue;
        }
        kept.push(line);
    }
    if message.is_empty() {
        message = error;
    }
    let from = kept.len().saturating_sub(TAIL_LINES);
    (message, kept[from..].iter().map(|l| l.trim_end().to_string()).collect())
}

/// `[PANIC main] at src/x.rs:10: boom` → `boom (src/x.rs:10)`.
fn panic_message(body: &str) -> String {
    let rest = body.split_once("] ").map_or(body, |x| x.1);
    match rest.strip_prefix("at ").and_then(|r| r.split_once(": ")) {
        Some((at, msg)) => format!("{} ({at})", msg.lines().next().unwrap_or("")),
        None => rest.lines().next().unwrap_or("").to_string(),
    }
}

/// The newest `game-*.log` in `dir` written since `since` (a little earlier, for the clocks' grain).
pub fn newest_log(dir: &Path, since: SystemTime) -> Option<PathBuf> {
    let from = since.checked_sub(Duration::from_secs(2)).unwrap_or(since);
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.starts_with("game-") && n.ends_with(".log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(t, _)| *t >= from)
        .max()
        .map(|(_, p)| p)
}

/// The end of the file (at most [`TAIL_BYTES`]), from a line's start.
fn read_tail(path: &Path) -> std::io::Result<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path)?;
    let len = f.metadata()?.len();
    let from = len.saturating_sub(TAIL_BYTES);
    f.seek(SeekFrom::Start(from))?;
    let mut bytes = Vec::new();
    f.take(TAIL_BYTES).read_to_end(&mut bytes)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Ok(if from > 0 { text.split_once('\n').map_or(String::new(), |x| x.1.to_string()) } else { text })
}

/// The notice for a game that ended with `exit` (not success), looking for its log in `logs` (files written since
/// `since`).
pub fn collect(exit: String, logs: &Path, since: SystemTime) -> CrashNote {
    let log = newest_log(logs, since);
    let (message, lines) = log.as_deref().and_then(|p| read_tail(p).ok()).map(|t| summarize(&t)).unwrap_or_default();
    CrashNote { exit, message, lines, log }
}

/// Open a file with the system's program for it (`xdg-open`, Explorer, `open`); does not wait for it.
pub fn open_path(path: &Path) -> Result<(), String> {
    let prog = if cfg!(windows) {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(prog)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("{prog}: {e}"))
}

/// A support file being made in the background.
#[derive(Debug)]
pub struct SupportJob {
    rx: std::sync::mpsc::Receiver<Result<PathBuf, String>>,
}

impl SupportJob {
    /// Run `exe --support-file <out>` (the game's own command: it prints the file's path) with `root` as the game
    /// folder; given up after `limit`.
    pub fn start(exe: &Path, root: &Path, out: &Path, limit: Duration) -> SupportJob {
        let (tx, rx) = std::sync::mpsc::channel();
        let (exe, root, out) = (exe.to_path_buf(), root.to_path_buf(), out.to_path_buf());
        std::thread::spawn(move || {
            let _ = tx.send(run_support(&exe, &root, &out, limit));
        });
        SupportJob { rx }
    }

    /// The result once it is there.
    pub fn poll(&self) -> Option<Result<PathBuf, String>> {
        match self.rx.try_recv() {
            Ok(r) => Some(r),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(_) => Some(Err("the command ended without an answer".into())),
        }
    }
}

fn run_support(exe: &Path, root: &Path, out: &Path, limit: Duration) -> Result<PathBuf, String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut cmd = Command::new(exe);
    cmd.arg("--support-file")
        .arg(out)
        .env("NFSU2_ROOT", root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    ob_core::cache::pass_to_child(&mut cmd);
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("{}: {e}", exe.display()))?;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(o) = stdout.as_mut() {
            let _ = std::io::Read::read_to_string(o, &mut s);
        }
        s
    });
    let t = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if t.elapsed() < limit => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("it took longer than {} seconds", limit.as_secs()));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    let said = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(status.to_string());
    }
    said.lines().rev().map(str::trim).find(|l| !l.is_empty()).map(PathBuf::from).ok_or_else(|| "it printed no file".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str = "Overbright 0.8 log, started 20261127-100000 UTC, linux x86_64, file ~/l.log\n\
        \x20   0.100 [INFO game] start\n\
        \x20   1.200 [WARN link] a thing\n\
        \x20   2.000 [PANIC main] at src/a.rs:10: link test: boom\n\
        backtrace:\n\
        \x20  0: std::panicking\n\
        \x20            at /rustc/x/panicking.rs:1\n\
        \x20  1: game::main\n\
        \x20   2.001 [WARN events] the last events (a panic):\n\
        window resized\n";

    #[test]
    fn a_panic_gives_its_message_and_the_lines_without_the_stack() {
        let (message, lines) = summarize(LOG);
        assert_eq!(message, "link test: boom (src/a.rs:10)");
        let all = lines.join("\n");
        assert!(all.contains("a thing") && all.contains("the last events") && all.contains("window resized"), "{all}");
        assert!(!all.contains("std::panicking") && !all.contains("game::main") && !all.contains("backtrace:"), "{all}");
    }

    #[test]
    fn without_a_panic_the_last_error_is_the_message_and_a_quiet_log_has_none() {
        let (m, _) = summarize("h\n    1.0 [ERROR game] the game stopped: no race\n    2.0 [INFO x] after\n");
        assert_eq!(m, "the game stopped: no race");
        assert_eq!(summarize("h\n    1.0 [INFO x] fine\n").0, "");
        assert_eq!(summarize("").1, Vec::<String>::new());
    }

    #[test]
    fn only_the_last_lines_are_kept() {
        let text: String = (0..100).map(|i| format!("{i:9.3} [INFO x] line {i}\n")).collect();
        let (_, lines) = summarize(&text);
        assert_eq!(lines.len(), TAIL_LINES);
        assert!(lines.last().unwrap().ends_with("line 99"));
    }

    #[test]
    fn the_newest_log_of_this_run_is_found() {
        let dir = crate::testkit::Scratch::new("crashnote");
        let logs = dir.path();
        assert_eq!(newest_log(logs, SystemTime::now()), None);
        std::fs::write(logs.join("game-1.log"), "x").unwrap();
        std::fs::write(logs.join("other.txt"), "x").unwrap();
        let since = SystemTime::now() - Duration::from_secs(5);
        assert_eq!(newest_log(logs, since), Some(logs.join("game-1.log")));
        // A file from before the run is not this run's.
        assert_eq!(newest_log(logs, SystemTime::now() + Duration::from_secs(60)), None);
    }
}
