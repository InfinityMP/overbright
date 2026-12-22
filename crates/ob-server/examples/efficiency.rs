//! The server's efficiency numbers (#794): `cargo run --release -p ob-server --example efficiency -- [PLAYERS ...]
//! [--secs N] [--seen]` (default: 16 and 64 players, 120 s, the full and the compact poses; `--seen`: what a player sees
//! of the others at 30, 60, 120 and 200 fps instead). Headless, in process, no sockets (see `tests/efficiency/harness.rs`).
#[allow(dead_code)]
#[path = "../tests/efficiency/harness.rs"]
mod harness;

use harness::{CountingAlloc, Params, Wire, fidelity, run};
use ob_server::InterestLimits;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

fn main() {
    let mut players = Vec::new();
    let mut secs = None;
    let mut seen = false;
    let mut a = std::env::args().skip(1);
    while let Some(x) = a.next() {
        if x == "--secs" {
            secs = a.next().and_then(|s| s.parse().ok());
        } else if x == "--seen" {
            seen = true;
        } else if let Ok(n) = x.parse::<usize>() {
            players.push(n);
        }
    }
    if players.is_empty() {
        players = vec![16, 64];
    }
    for n in players {
        if seen {
            for fps in [30, 60, 120, 200] {
                for wire in [Wire::Full, Wire::Compact] {
                    println!("{n} players at {fps} fps, {wire:?}\n{}", fidelity(wire, n, fps, secs.unwrap_or(40.0)));
                }
            }
            continue;
        }
        for wire in [Wire::Full, Wire::Compact] {
            let interest = InterestLimits::default();
            println!("{}", run(&Params { wire, players: n, secs: secs.unwrap_or(120.0), interest }));
        }
    }
}
