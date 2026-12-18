//! `ob-verify-worker`: one run, re-simulated in a locked-down process (docs/developing/verify-worker.md). The server
//! starts it per run (`ob_verify_worker::pool`); it reads the request on stdin and writes the answer on stdout. Not
//! for running by hand.
//!
//! Options: `--data DIR` (the operator's own copy of the game, the only files it can read), `--require-sandbox`
//! (refuse every run when a sandbox layer is missing).
use ob_verify_worker::child;

fn main() {
    std::process::exit(child::main(ob_verify_worker::operator_data));
}
