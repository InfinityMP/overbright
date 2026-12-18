//! Overbright's locked-down verify worker (docs/developing/verify-worker.md, #728).
//!
//! A server re-simulates a submitted run with `ob_verify::verify`, which reads a file a stranger wrote. That runs in a
//! process of its own, one per run, so nothing the run does reaches the server:
//!
//! - **The server's side** ([`pool`]): [`pool::Pool`] holds a bounded queue (a full queue answers [`pool::Busy`] at
//!   once, it never blocks) and a fixed number of workers, each running one worker process at a time
//!   ([`pool::run_one`]). The process starts with a cleared environment, `/` as its folder, hard resource limits
//!   (CPU time, address space, no file writes, few open files, no core file) and `no_new_privs`; a wall-clock limit
//!   kills it. Whatever happens to it (a crash, a panic, a limit, a time-out, a broken answer) the caller gets a plain
//!   [`ob_verify::Report`] that refuses the run, never an error of its own.
//! - **The worker's side** ([`child`]): [`child::serve`] locks the process down before it reads a byte of the run
//!   (on Linux: Landlock, files read-only beneath the operator's data and no network; then a seccomp allowlist of
//!   system calls: no sockets, no file writes, no new programs or processes), reads the request from stdin, has the
//!   operator's data build the world source (#729's hook, [`child::Loaded`]), runs the verifier and writes the answer
//!   to stdout ([`wire`]).
//!
//! The `ob-verify-worker` program is the worker's side with the operator's data as its world source.

pub mod child;
mod lockdown;
pub mod pool;
pub mod wire;

/// The operator's data as the world source (#729): the copy at `--data` is checked against the known edition and its
/// tables read, inside the sandbox (read-only files, no network). The run's world is built from it; the settings the
/// run is verified under come with the request ([`wire::RequestHead::settings`]). The `ob-verify-worker` program's
/// loader, and a server's tests that start their own binary as the worker.
pub fn operator_data(data: Option<&std::path::Path>) -> Result<child::Loaded, String> {
    use ob_operator::{OperatorCopy, OperatorData, OwnedOperatorSource};
    let dir = data.ok_or("no game data given (--data)")?;
    let copy = OperatorCopy::open(dir).map_err(|e| e.to_string())?;
    let data = OperatorData::load(copy).map_err(|e| e.to_string())?;
    let here = ob_verify::Here::this_build(data.copy().data_hash(), "");
    Ok(child::Loaded { here, source: Box::new(OwnedOperatorSource { data }) })
}
