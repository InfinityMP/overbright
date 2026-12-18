//! The server's side: worker processes under hard limits, fed by a bounded queue.
//!
//! [`run_one`] runs one run in one worker process and always returns a [`Verified`]: a worker that crashes, passes a
//! limit, runs out of time or writes no readable answer becomes a report that refuses the run in plain words
//! ([`Refusal::Limit`] for a limit or the time, [`Refusal::Stopped`] for the rest). [`Pool`] runs at most
//! `workers` of them at once; a submission past the queue's room is refused at once ([`Busy`]), so the server's own
//! loop keeps answering whatever the workers do. Storing results is the caller's.
use crate::wire;
use ob_verify::{Limits, Refusal, Report};
use std::ffi::OsString;
use std::io::Read;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The worker program and its options (`--data DIR`, `--require-sandbox`; child::Args).
#[derive(Clone, Debug)]
pub struct WorkerCommand {
    pub program: PathBuf,
    pub args: Vec<OsString>,
}

/// The hard limits of one worker process (docs/developing/verify-worker.md, "Limits").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorkerLimits {
    /// The verifier's own limits (file size, lines, ticks, its own wall-clock check).
    pub verify: Limits,
    /// Wall-clock time from start to answer; past it the process is killed.
    pub wall: Duration,
    /// CPU seconds (RLIMIT_CPU; the kernel stops the process).
    pub cpu_seconds: u64,
    /// Address space in bytes (RLIMIT_AS): every allocation past it fails and the worker stops.
    pub memory_bytes: u64,
    /// Open files at once (RLIMIT_NOFILE).
    pub open_files: u64,
    /// The largest answer read from the worker, bytes.
    pub max_answer: usize,
    /// The most of the worker's error output kept for the log, bytes.
    pub max_log: usize,
}

impl Default for WorkerLimits {
    fn default() -> WorkerLimits {
        WorkerLimits {
            verify: Limits::default(),
            wall: Duration::from_secs(180),
            cpu_seconds: 150,
            memory_bytes: 3 << 30,
            open_files: 64,
            max_answer: 1 << 20,
            max_log: 8 << 10,
        }
    }
}

/// The run was not taken: the queue is full. Try again later (the server answers "busy").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Busy;

/// What a worker gave for one run: the report (a refusal in words whenever the worker failed), the sandbox layers it
/// ran under (empty when it gave no answer) and its error output for the operator's log (cut to `max_log`).
#[derive(Clone, Debug, PartialEq)]
pub struct Verified {
    pub report: Report,
    pub sandbox: Vec<String>,
    pub log: String,
}

fn refused(r: Refusal, log: String) -> Verified {
    Verified { report: Report::refused(r), sandbox: vec![], log }
}

/// Runs one run in a worker process of its own. Never fails and never panics on what the worker does: every way it
/// can end is a [`Verified`] whose report refuses the run in words.
pub fn run_one(cmd: &WorkerCommand, limits: &WorkerLimits, run: &[u8]) -> Verified {
    run_one_with(cmd, limits, run, "")
}

/// [`run_one`] under the gameplay settings `settings` (as a run's `settings=` words them; empty: all native).
pub fn run_one_with(cmd: &WorkerCommand, limits: &WorkerLimits, run: &[u8], settings: &str) -> Verified {
    if run.len() > limits.verify.max_bytes {
        let why = format!("the file is {} bytes, the limit is {}", run.len(), limits.verify.max_bytes);
        return refused(Refusal::Limit(why), String::new());
    }
    let mut child = match spawn(cmd, limits) {
        Ok(c) => c,
        Err(e) => return refused(Refusal::Stopped(format!("the verify worker could not start: {e}")), String::new()),
    };
    let start = Instant::now();
    let deadline = start + limits.wall;
    let mut stdin = child.stdin.take();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = std::sync::mpsc::channel::<Vec<u8>>();
    let (outcome, log) = std::thread::scope(|s| {
        s.spawn(move || {
            if let Some(w) = stdin.as_mut() {
                // A worker that stops early closes its end: the write fails, the answer (or its absence) says why.
                let _ = wire::write_request_with(w, &limits.verify, settings, run);
            }
            drop(stdin);
        });
        s.spawn(move || {
            let mut buf = Vec::new();
            if let Some(r) = stdout {
                let _ = r.take(limits.max_answer as u64 + 1).read_to_end(&mut buf);
            }
            let _ = tx.send(buf);
        });
        let log = s.spawn(move || {
            let mut buf = Vec::new();
            if let Some(mut r) = stderr {
                let _ = (&mut r).take(limits.max_log as u64).read_to_end(&mut buf);
                // Drain the rest so the worker never blocks on a full pipe.
                let _ = std::io::copy(&mut r, &mut std::io::sink());
            }
            String::from_utf8_lossy(&buf).into_owned()
        });
        let out = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())).ok();
        let status = match out {
            Some(_) => wait_until(&mut child, deadline),
            None => None,
        };
        let timed_out = status.is_none();
        let status = match status {
            Some(s) => Some(s),
            None => {
                kill(&mut child);
                child.wait().ok()
            }
        };
        let log = log.join().unwrap_or_default();
        ((out, status, timed_out), log)
    });
    let (out, status, timed_out) = outcome;
    if timed_out {
        let why = format!("the verify worker passed its time limit ({} s) and was stopped", limits.wall.as_secs_f32());
        return refused(Refusal::Limit(why), log);
    }
    let status = status.expect("waited");
    if let Some(why) = stopped_by(&status, &log, limits) {
        return refused(why, log);
    }
    let out = out.unwrap_or_default();
    if out.len() > limits.max_answer {
        return refused(Refusal::Stopped("the verify worker's answer was too long".into()), log);
    }
    match wire::read_answer(&out) {
        Ok(a) if status.success() => Verified { report: a.report, sandbox: a.sandbox, log },
        Ok(_) => refused(Refusal::Stopped(format!("the verify worker ended with {status}")), log),
        Err(e) => refused(Refusal::Stopped(format!("the verify worker gave no answer ({status}): {e}")), log),
    }
}

/// Why a worker that ended by a signal stopped, in words (None: it exited by itself).
fn stopped_by(status: &ExitStatus, log: &str, limits: &WorkerLimits) -> Option<Refusal> {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        let sig = status.signal()?;
        let memory = log.contains("memory allocation of") || log.contains("out of memory");
        return Some(match sig {
            libc::SIGXCPU => {
                Refusal::Limit(format!("the verify worker passed its CPU limit ({} s)", limits.cpu_seconds))
            }
            libc::SIGXFSZ => Refusal::Stopped("the verify worker tried to write a file".into()),
            libc::SIGABRT if memory => {
                Refusal::Limit(format!("the verify worker passed its memory limit ({} MiB)", limits.memory_bytes >> 20))
            }
            libc::SIGKILL => Refusal::Limit("the verify worker was killed (a CPU or memory limit)".into()),
            s => Refusal::Stopped(format!("the verify worker stopped with signal {s}")),
        });
    }
    #[cfg(not(unix))]
    {
        let _ = (status, log, limits);
        None
    }
}

fn wait_until(child: &mut Child, deadline: Instant) -> Option<ExitStatus> {
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Some(s),
            Ok(None) => {}
            Err(_) => return None,
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn kill(child: &mut Child) {
    #[cfg(unix)]
    {
        // The worker leads its own process group: the whole group goes (it can start no process of its own under
        // seccomp, but elsewhere it could).
        // SAFETY: kill with a pid this process started and has not reaped yet.
        unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
    }
    let _ = child.kill();
}

fn spawn(cmd: &WorkerCommand, limits: &WorkerLimits) -> std::io::Result<Child> {
    let mut c = Command::new(&cmd.program);
    c.args(&cmd.args)
        .env_clear()
        // Few malloc arenas: the worker's threads load cars side by side, and each arena reserves address space.
        .env("MALLOC_ARENA_MAX", "2")
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
        let l = *limits;
        // SAFETY: the hook only makes async-signal-safe system calls (setrlimit, prctl) with plain integers.
        unsafe { c.pre_exec(move || set_limits(&l)) };
    }
    #[cfg(not(unix))]
    let _ = limits;
    c.spawn()
}

/// The child's limits, set between fork and exec (async-signal-safe calls only).
#[cfg(unix)]
fn set_limits(l: &WorkerLimits) -> std::io::Result<()> {
    fn set(res: libc::c_int, soft: u64, hard: u64) -> std::io::Result<()> {
        let r = libc::rlimit { rlim_cur: soft as libc::rlim_t, rlim_max: hard as libc::rlim_t };
        // SAFETY: setrlimit with a valid pointer to a local.
        if unsafe { libc::setrlimit(res as _, &r) } != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(())
    }
    set(libc::RLIMIT_CPU as _, l.cpu_seconds, l.cpu_seconds + 1)?;
    set(libc::RLIMIT_AS as _, l.memory_bytes, l.memory_bytes)?;
    set(libc::RLIMIT_FSIZE as _, 0, 0)?;
    set(libc::RLIMIT_CORE as _, 0, 0)?;
    set(libc::RLIMIT_NOFILE as _, l.open_files, l.open_files)?;
    #[cfg(target_os = "linux")]
    {
        set(libc::RLIMIT_MEMLOCK as _, 0, 0)?;
        set(libc::RLIMIT_MSGQUEUE as _, 0, 0)?;
        // SAFETY: prctl with integer arguments only.
        unsafe {
            if libc::prctl(libc::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            // The worker goes when the thread that started it goes (the server stopped).
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL, 0, 0, 0);
        }
    }
    Ok(())
}

/// How many workers run at once and how many runs wait.
#[derive(Clone, Debug)]
pub struct PoolConfig {
    pub command: WorkerCommand,
    pub limits: WorkerLimits,
    /// Worker processes at once (a CPU cap: one core each). At least 1.
    pub workers: usize,
    /// Runs waiting for a worker; past it a submission is [`Busy`].
    pub queue: usize,
}

type Done = Box<dyn FnOnce(Verified) + Send>;

struct Job {
    run: Vec<u8>,
    settings: String,
    done: Done,
}

#[derive(Default)]
struct Counts {
    queued: AtomicUsize,
    running: AtomicUsize,
    peak: AtomicUsize,
}

/// A fixed number of worker threads, each running one worker process at a time, fed by a bounded queue.
pub struct Pool {
    tx: Option<SyncSender<Job>>,
    threads: Vec<JoinHandle<()>>,
    counts: Arc<Counts>,
}

/// A submitted run's answer, when it comes.
pub struct Ticket(Receiver<Verified>);

impl Ticket {
    /// Waits for the answer.
    pub fn wait(self) -> Verified {
        self.0.recv().unwrap_or_else(|_| refused(Refusal::Stopped("the verify pool stopped".into()), String::new()))
    }

    /// The answer, if it has come.
    pub fn try_get(&self) -> Option<Verified> {
        self.0.try_recv().ok()
    }
}

impl Pool {
    pub fn new(cfg: PoolConfig) -> Pool {
        let (tx, rx) = std::sync::mpsc::sync_channel::<Job>(cfg.queue);
        let rx = Arc::new(Mutex::new(rx));
        let counts = Arc::new(Counts::default());
        let threads = (0..cfg.workers.max(1))
            .map(|i| {
                let rx = Arc::clone(&rx);
                let counts = Arc::clone(&counts);
                let cfg = cfg.clone();
                std::thread::Builder::new()
                    .name(format!("verify-worker-{i}"))
                    .spawn(move || {
                        loop {
                            let job = match rx.lock() {
                                Ok(r) => r.recv(),
                                Err(_) => return,
                            };
                            let Ok(job) = job else { return };
                            counts.queued.fetch_sub(1, Ordering::SeqCst);
                            let now = counts.running.fetch_add(1, Ordering::SeqCst) + 1;
                            counts.peak.fetch_max(now, Ordering::SeqCst);
                            let answer = run_one_with(&cfg.command, &cfg.limits, &job.run, &job.settings);
                            counts.running.fetch_sub(1, Ordering::SeqCst);
                            (job.done)(answer);
                        }
                    })
                    .expect("a verify worker thread")
            })
            .collect();
        Pool { tx: Some(tx), threads, counts }
    }

    /// Queues `run`; `done` gets its answer on a worker thread (for an async server: send it on a channel). Returns
    /// [`Busy`] at once when the queue is full.
    pub fn submit_with(&self, run: Vec<u8>, done: impl FnOnce(Verified) + Send + 'static) -> Result<(), Busy> {
        self.submit_settings(run, String::new(), done)
    }

    /// [`Self::submit_with`] under the gameplay settings `settings` (the trial's; empty: all native).
    pub fn submit_settings(
        &self,
        run: Vec<u8>,
        settings: String,
        done: impl FnOnce(Verified) + Send + 'static,
    ) -> Result<(), Busy> {
        let tx = self.tx.as_ref().ok_or(Busy)?;
        self.counts.queued.fetch_add(1, Ordering::SeqCst);
        match tx.try_send(Job { run, settings, done: Box::new(done) }) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.counts.queued.fetch_sub(1, Ordering::SeqCst);
                Err(Busy)
            }
        }
    }

    /// Queues `run` and returns a [`Ticket`] for its answer, or [`Busy`] at once when the queue is full.
    pub fn submit(&self, run: Vec<u8>) -> Result<Ticket, Busy> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.submit_with(run, move |a| {
            let _ = tx.send(a);
        })?;
        Ok(Ticket(rx))
    }

    /// Runs waiting for a worker.
    pub fn queued(&self) -> usize {
        self.counts.queued.load(Ordering::SeqCst)
    }

    /// Worker processes running now.
    pub fn running(&self) -> usize {
        self.counts.running.load(Ordering::SeqCst)
    }

    /// The most worker processes that ran at once since the pool started.
    pub fn peak_running(&self) -> usize {
        self.counts.peak.load(Ordering::SeqCst)
    }
}

impl Drop for Pool {
    /// Takes no new runs, lets the queued ones finish (each within its wall limit) and joins the threads.
    fn drop(&mut self) {
        self.tx = None;
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}
