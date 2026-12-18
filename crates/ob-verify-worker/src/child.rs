//! The worker's side: one run, in a process that locked itself down first.
//!
//! Order: lock down (Landlock, then the seccomp allowlist: [`crate::lockdown`]), read the request from stdin, have the
//! operator's data build the world source ([`Loaded`]), verify, write the answer to stdout, exit. Hostile bytes are
//! only read after the lockdown. Every failure on the way is an answer that refuses the run in words; the server
//! turns a worker that writes no answer at all (a crash) into the same.
use crate::wire::{self, Answer};
use ob_verify::{Here, Refusal, Report, WorldSource};
use std::ffi::OsString;
use std::io::Write;
use std::panic::AssertUnwindSafe;
use std::path::{Path, PathBuf};

/// What the operator's data gives the worker (#729's hook): what this verifier is (the build, math, the data's hash
/// and the gameplay settings it verifies under) and the world source that builds a run's start from that data.
///
/// The `ob-verify-worker` program fills it from the operator's prepared copy (`ob-operator`, #729); tests fill it
/// with stub sources. Loading runs inside the sandbox: it may read files beneath `--data` only, and start threads,
/// but not write a file or open a socket.
pub struct Loaded {
    pub here: Here,
    pub source: Box<dyn WorldSource>,
}

/// The worker's command line (from the server, never from the run).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Args {
    /// `--data DIR`: the operator's prepared data, readable (nothing else is).
    pub data: Option<PathBuf>,
    /// `--require-sandbox`: refuse every run when a sandbox layer is missing (an old kernel without Landlock).
    pub require_sandbox: bool,
}

impl Args {
    /// Reads `--data DIR` and `--require-sandbox`; anything else is refused in words.
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
        let mut out = Args::default();
        let mut it = args.into_iter();
        while let Some(a) = it.next() {
            match a.to_str() {
                Some("--data") => out.data = Some(it.next().ok_or("--data needs a folder")?.into()),
                Some("--require-sandbox") => out.require_sandbox = true,
                _ => return Err(format!("unknown worker option {}", a.to_string_lossy())),
            }
        }
        Ok(out)
    }
}

/// The worker program's `main`: reads its options from its command line and serves one run on stdin/stdout. Returns
/// the exit code (0 when an answer was written).
pub fn main(load: impl FnOnce(Option<&Path>) -> Result<Loaded, String>) -> i32 {
    let args = Args::parse(std::env::args_os().skip(1));
    serve(args, load)
}

/// Serves one run: lock down, read the request, load, verify, answer. Returns the exit code (0 when an answer was
/// written, 2 when stdout was gone).
pub fn serve(args: Result<Args, String>, load: impl FnOnce(Option<&Path>) -> Result<Loaded, String>) -> i32 {
    let (report, sandbox) = match args {
        Err(e) => (Report::refused(Refusal::Stopped(format!("the verify worker was started wrongly: {e}"))), vec![]),
        Ok(args) => one_run(&args, load),
    };
    let mut out = std::io::stdout().lock();
    match wire::write_answer(&mut out, &Answer { report, sandbox }) {
        Ok(()) => 0,
        Err(_) => 2,
    }
}

fn one_run(args: &Args, load: impl FnOnce(Option<&Path>) -> Result<Loaded, String>) -> (Report, Vec<String>) {
    let read: Vec<PathBuf> = args.data.iter().cloned().collect();
    let applied = crate::lockdown::lock_down(&read);
    let sandbox = applied.words();
    if !applied.complete() && args.require_sandbox {
        let why = format!("the verify worker's sandbox is not complete ({})", sandbox.join("; "));
        return (Report::refused(Refusal::Stopped(why)), sandbox);
    }
    let mut stdin = std::io::stdin().lock();
    let head = match wire::read_request_head(&mut stdin) {
        Ok(h) => h,
        Err(e) => return (Report::refused(Refusal::NotARun(e)), sandbox),
    };
    let cap = (head.limits.max_bytes as u64).min(wire::MAX_RUN);
    if head.run_len > cap {
        let why = format!("the file is {} bytes, the limit is {cap}", head.run_len);
        return (Report::refused(Refusal::Limit(why)), sandbox);
    }
    let run = match wire::read_run(&mut stdin, head.run_len) {
        Ok(r) => r,
        Err(e) => return (Report::refused(Refusal::NotARun(e)), sandbox),
    };
    drop(stdin);
    let loaded = match std::panic::catch_unwind(AssertUnwindSafe(|| load(args.data.as_deref()))) {
        Ok(Ok(l)) => l,
        Ok(Err(e)) => return (Report::refused(Refusal::CannotHere(format!("the server's game data: {e}"))), sandbox),
        Err(p) => {
            let why = format!("loading the server's game data stopped: {}", panic_words(&p));
            return (Report::refused(Refusal::Stopped(why)), sandbox);
        }
    };
    let Loaded { mut here, mut source } = loaded;
    // The settings the server verifies this run under (the trial's, checked against the run's `settings=` before).
    here.settings = head.settings;
    let report = match std::panic::catch_unwind(AssertUnwindSafe(|| {
        ob_verify::verify(&run, &here, source.as_mut(), &head.limits)
    })) {
        Ok(r) => r,
        Err(p) => Report::refused(Refusal::Stopped(format!("the verifier stopped: {}", panic_words(&p)))),
    };
    let _ = std::io::stderr().flush();
    (report, sandbox)
}

fn panic_words(p: &Box<dyn std::any::Any + Send>) -> String {
    let s = p.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| p.downcast_ref::<String>().cloned());
    s.unwrap_or_else(|| "a panic".into()).chars().take(300).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_read_and_unknown_ones_refused() {
        let a = Args::parse(["--data", "/srv/ob", "--require-sandbox"].map(OsString::from)).unwrap();
        assert_eq!(a, Args { data: Some("/srv/ob".into()), require_sandbox: true });
        assert!(Args::parse(["--data"].map(OsString::from)).is_err());
        assert!(Args::parse(["--net"].map(OsString::from)).is_err());
        assert_eq!(Args::parse([]).unwrap(), Args::default());
    }
}
