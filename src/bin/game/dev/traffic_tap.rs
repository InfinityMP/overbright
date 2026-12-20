//! The shared-traffic trace (#864, `--flow server-world` with `OB_SW_TRAFFIC`, `scripts/checks/online_two_hosts.sh`
//! case `server-traffic`): a game's own record of the traffic cars it sent (as the owner) and received (as a member), one
//! line per car and send, keyed by the send's time on the server's clock, so the check can set the games' records side
//! by side: the same send must hold the same car, to the bit, in every game that has it. Off unless a flow turns it on;
//! the shipped game has no tap (the stubs in `dev_hooks`).
//!
//! Lines: `S <sent_us> <id> <hash> <x> <y> <vx> <vy>` the cars this game sent, `R …` the cars it received, `D <grid_us>
//! <id> <hash> <x> <y>` a car as drawn at a time on a 100 ms grid of the server's clock, `E <server_us> <text>` an event.
#![deny(clippy::disallowed_methods)] // order audit (docs/developing/determinism.md)

use ob_net_proto::SharedCar;
use ob_world::traffic::shared::SharedCarState;
use std::fmt::Write as _;
use std::sync::Mutex;

static TAP: Mutex<Option<String>> = Mutex::new(None);

/// Starts the record.
pub(crate) fn start() {
    *TAP.lock().unwrap() = Some(String::new());
}

/// FNV-1a over a car's wire fields: identity, model, flags and the three vectors' f32 bits.
pub(crate) fn hash(c: &SharedCar) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |b: &[u8]| {
        for &x in b {
            h = (h ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    eat(&c.id.to_le_bytes());
    eat(&c.model.to_le_bytes());
    eat(&c.flags.to_le_bytes());
    for f in c.position.iter().chain(&c.orientation).chain(&c.velocity) {
        eat(&f.to_bits().to_le_bytes());
    }
    h
}

fn put(tag: char, sent_us: u32, c: &SharedCar) -> String {
    format!(
        "{tag} {sent_us} {} {:016x} {:.2} {:.2} {:.2} {:.2}\n",
        c.id, hash(c), c.position[0], c.position[1], c.velocity[0], c.velocity[1]
    )
}

/// The cars this game sent this tick (the owner's batches).
pub(crate) fn out(batches: &[(f64, Vec<SharedCarState>)]) {
    let mut g = TAP.lock().unwrap();
    let Some(s) = g.as_mut() else { return };
    for (t, cars) in batches {
        let sent_us = (t * 1e6) as u64 as u32;
        for c in cars {
            s.push_str(&put('S', sent_us, &crate::online_traffic::car_out(c)));
        }
    }
}

/// The cars the server passed on to this game.
pub(crate) fn received(batches: &[(f64, Vec<SharedCar>)]) {
    let mut g = TAP.lock().unwrap();
    let Some(s) = g.as_mut() else { return };
    for (t, cars) in batches {
        let sent_us = (t * 1e6).round() as u64 as u32;
        for c in cars {
            s.push_str(&put('R', sent_us, c));
        }
    }
}

/// A car as drawn at the grid time `grid_us`.
pub(crate) fn drawn(grid_us: u32, c: &SharedCarState) {
    let mut g = TAP.lock().unwrap();
    let Some(s) = g.as_mut() else { return };
    let w = crate::online_traffic::car_out(c);
    let _ = writeln!(s, "D {grid_us} {} {:016x} {:.2} {:.2}", w.id, hash(&w), w.position[0], w.position[1]);
}

/// An event line at server time `server_us`.
pub(crate) fn event(server_us: u64, text: &str) {
    let mut g = TAP.lock().unwrap();
    if let Some(s) = g.as_mut() {
        let _ = writeln!(s, "E {} {text}", server_us as u32);
    }
}

/// Writes the record to `path` and stops it.
pub(crate) fn finish(path: &std::path::Path) -> std::io::Result<()> {
    match TAP.lock().unwrap().take() {
        Some(s) => std::fs::write(path, s),
        None => Ok(()),
    }
}
