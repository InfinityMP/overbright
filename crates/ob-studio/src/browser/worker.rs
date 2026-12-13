//! Reading a file that came from outside in a process of its own, with a time limit, a memory limit (where the
//! system has one to give) and a cap on what it may hand back. A file that makes the reader run away, crash or
//! write without end ends that process only: Studio and the mod are untouched, and the import says so.
//!
//! The worker is `overbright-studio-cli --worker-read-gltf <file>` ([`run_worker`]): it reads the file with
//! [`super::import::read_gltf`] and writes the result as JSON on its standard output. [`read`] starts it from the
//! program found beside the running one (or named by `OB_STUDIO_WORKER`); with none to be found the file is read in
//! this process, behind a panic guard, and still under the file size limits of the reader.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::import::{Foreign, Refusal, read_gltf};

/// The argument that makes the command-line program a worker.
pub const WORKER_ARG: &str = "--worker-read-gltf";
/// The worker is stopped after this long.
pub const TIME_LIMIT: Duration = Duration::from_secs(20);
/// Address space a worker may use on a system with limits (Linux, macOS), in KiB.
pub const MEMORY_LIMIT_KIB: u64 = 3 << 20;
/// What a worker may hand back before it is stopped.
pub const OUTPUT_LIMIT: usize = 256 << 20;

/// The worker's side: read `path`, print the result (`{"ok": Foreign}` or `{"refused": [reasons]}`).
pub fn run_worker(path: &Path) -> i32 {
    no_crash_dumps();
    let doc = match read_gltf(path) {
        Ok(f) => serde_json::json!({ "ok": f }),
        Err(r) => serde_json::json!({ "refused": r.0 }),
    };
    println!("{doc}");
    0
}

/// A worker that crashes leaves nothing behind: no core file, and no wait for a system crash handler (which can keep
/// the dead process from being reaped for seconds under load, long enough for the deadline to call a crash a hang).
fn no_crash_dumps() {
    #[cfg(target_os = "linux")]
    // SAFETY: prctl with PR_SET_DUMPABLE only sets a flag of this process.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
}

/// The program that can act as the worker, when there is one.
pub fn worker_program() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OB_STUDIO_WORKER").map(PathBuf::from) {
        return p.is_file().then_some(p);
    }
    let me = std::env::current_exe().ok()?;
    let name = if cfg!(windows) { "overbright-studio-cli.exe" } else { "overbright-studio-cli" };
    if me.file_name().is_some_and(|n| n == name) {
        return Some(me);
    }
    let p = me.parent()?.join(name);
    p.is_file().then_some(p)
}

/// Read `path` in a worker: its [`Foreign`] or why not.
pub fn read(path: &Path) -> Result<Foreign, Refusal> {
    match worker_program() {
        Some(p) => read_with(&p, path),
        None => std::panic::catch_unwind(|| read_gltf(path)).unwrap_or_else(|_| {
            Err(Refusal::from("reading the file failed unexpectedly: it was left alone".to_string()))
        }),
    }
}

fn command(program: &Path, file: &Path) -> Command {
    #[cfg(unix)]
    {
        let mut c = Command::new("sh");
        c.arg("-c")
            .arg(format!("ulimit -v {MEMORY_LIMIT_KIB} 2>/dev/null; exec \"$0\" \"$@\""))
            .arg(program)
            .arg(WORKER_ARG)
            .arg(file);
        c
    }
    #[cfg(not(unix))]
    {
        let mut c = Command::new(program);
        c.arg(WORKER_ARG).arg(file);
        c
    }
}

/// [`read`] with a given worker program and the standard limits.
pub fn read_with(program: &Path, file: &Path) -> Result<Foreign, Refusal> {
    read_limited(program, file, TIME_LIMIT, OUTPUT_LIMIT)
}

/// [`read`] with given limits (the tests use small ones).
pub fn read_limited(program: &Path, file: &Path, time: Duration, cap: usize) -> Result<Foreign, Refusal> {
    let untouched = "Studio and your mod are untouched";
    let mut child = command(program, file)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| Refusal::from(format!("cannot start the file reader: {e}")))?;
    let mut out = child.stdout.take().ok_or_else(|| Refusal::from("cannot start the file reader".to_string()))?;
    // A thread collects the output so a full pipe never stalls the worker, and stops at the cap.
    let ran_away = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = ran_away.clone();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut chunk = [0u8; 1 << 16];
        loop {
            match out.read(&mut chunk) {
                Ok(0) | Err(_) => return (buf, false),
                Ok(n) => {
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.len() > cap {
                        flag.store(true, std::sync::atomic::Ordering::SeqCst);
                        return (buf, true);
                    }
                }
            }
        }
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            // The output ending is not the worker ending: at exit the pipe closes a moment before the process can
            // be reaped, which under load is long enough to mistake a finished worker for a stuck one. Only the
            // deadline or a runaway cuts it short.
            Ok(None) if start.elapsed() > time || ran_away.load(std::sync::atomic::Ordering::SeqCst) => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(10)),
            Err(_) => break None,
        }
    };
    // A stopped worker's own children may hold the pipe open: only a reader that has ended is waited for.
    let (bytes, over) =
        if status.is_some() || reader.is_finished() { reader.join().unwrap_or_default() } else { (Vec::new(), false) };
    if over {
        return Err(format!(
            "reading the file ran away (more than {} MB of output): it was stopped. {untouched}",
            cap >> 20
        )
        .into());
    }
    let Some(status) = status else {
        if bytes.is_empty() || start.elapsed() > time {
            return Err(
                format!("reading the file took longer than {} s: it was stopped. {untouched}", time.as_secs()).into()
            );
        }
        return Err(format!("reading the file failed. {untouched}").into());
    };
    if !status.success() {
        return Err(format!("the file made its reader crash (it was a worker process: {untouched})").into());
    }
    let doc: serde_json::Value = serde_json::from_slice(&bytes)
        .map_err(|_| Refusal::from(format!("the file reader gave no answer. {untouched}")))?;
    if let Some(r) = doc.get("refused").and_then(|r| r.as_array()) {
        return Err(Refusal(r.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()));
    }
    serde_json::from_value(doc["ok"].clone())
        .map_err(|_| Refusal::from(format!("the file reader's answer does not read. {untouched}")))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn script(tag: &str, body: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ob-worker-{tag}-{}", ob_core::unique_tag()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("worker.sh");
        ob_testkit::write_script(&p, &format!("#!/bin/sh\n{body}\n"));
        p
    }

    fn err(body: &str, time: Duration, cap: usize) -> String {
        read_limited(&script("t", body), Path::new("x.gltf"), time, cap).unwrap_err().to_string()
    }

    #[test]
    fn a_crash_a_hang_and_a_runaway_end_the_worker_only() {
        let long = Duration::from_secs(10);
        // A signal death that leaves no core dump: a dump handler of the system (systemd-coredump, apport) can keep a
        // dead script from being reaped for longer than the limit under load, which says nothing about the worker.
        assert!(err("kill -KILL $$", long, 1 << 20).contains("crash"));
        assert!(err("exit 3", long, 1 << 20).contains("crash"));
        assert!(err("echo nonsense", long, 1 << 20).contains("no answer"));
        let t = Instant::now();
        assert!(err("sleep 30", Duration::from_millis(300), 1 << 20).contains("took longer"));
        assert!(t.elapsed() < Duration::from_secs(5));
        assert!(err("yes", long, 1 << 16).contains("ran away"));
    }

    /// Not a test of its own: the child that [`a_worker_that_segfaults_is_a_crash`] starts. With `OB_TEST_CRASH_CHILD`
    /// set it crashes itself the way a worker does (`dump` leaves out the worker's own no-dump step).
    #[test]
    fn crash_child() {
        let Ok(how) = std::env::var("OB_TEST_CRASH_CHILD") else { return };
        if how != "dump" {
            no_crash_dumps();
        }
        // SAFETY: raising a signal on this process, which is the point (the runtime's own handler is taken off first,
        // or it would swallow the signal).
        unsafe {
            libc::signal(libc::SIGSEGV, libc::SIG_DFL);
            libc::raise(libc::SIGSEGV);
        }
    }

    fn segv_script(how: &str) -> PathBuf {
        let me = std::env::current_exe().unwrap();
        script("segv", &format!("OB_TEST_CRASH_CHILD={how} exec {} browser::worker::tests::crash_child --exact --test-threads=1", me.display()))
    }

    #[test]
    fn a_worker_that_segfaults_is_a_crash() {
        let msg = |how: &str, time| {
            read_limited(&segv_script(how), Path::new("x.gltf"), time, 1 << 20).unwrap_err().to_string()
        };
        let m = msg("worker", Duration::from_secs(10));
        assert!(m.contains("crash"), "got: {m}");
    }

    #[test]
    #[ignore = "measurement: crash verdicts at a short limit, with and without the worker's no-dump step"]
    fn probe() {
        for how in ["dump", "worker"] {
            let s = segv_script(how);
            let mut crash = 0;
            for _ in 0..40 {
                let m = read_limited(&s, Path::new("x"), Duration::from_millis(120), 1 << 20).unwrap_err().to_string();
                crash += m.contains("crash") as u32;
            }
            eprintln!("PROBE {how}: {crash} of 40 reported as crash");
        }
    }

    #[test]
    fn answers_come_back() {
        let ok = script("ok", r#"echo '{"ok":{"sets":[],"prims":[],"model":"A","hash":null,"origin":null}}'"#);
        let f = read_limited(&ok, Path::new("x"), Duration::from_secs(10), 1 << 20).unwrap();
        assert_eq!(f.model.as_deref(), Some("A"));
        let no = script("no", r#"echo '{"refused":["a","b"]}'"#);
        let r = read_limited(&no, Path::new("x"), Duration::from_secs(10), 1 << 20).unwrap_err();
        assert_eq!(r.0, vec!["a", "b"]);
    }
}
