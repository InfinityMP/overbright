//! The server's efficiency budget (#794, #795, #796): bot players in one world instance on the Hub and its outbox (see
//! `efficiency/harness.rs`), held to a budget on what is the same on every machine: bytes and datagrams per player per
//! second, heap per player, and what a player sees of the others. CPU time is printed (`cargo test --release -p ob-server
//! --test efficiency -- --nocapture`) and held only to a ceiling a busy machine does not reach (this thread's CPU, release
//! build only), so the test cannot flake.

#[path = "efficiency/harness.rs"]
mod harness;

use harness::{CountingAlloc, Fidelity, Params, Report, Seen, Wire, fidelity, run};
use ob_server::InterestLimits;

#[global_allocator]
static ALLOC: CountingAlloc = CountingAlloc;

/// One test at a time, so the CPU numbers of one are not another's (the allocator counts each thread for itself).
static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn alone() -> std::sync::MutexGuard<'static, ()> {
    ALONE.lock().unwrap_or_else(|e| e.into_inner())
}

fn go(players: usize, wire: Wire) -> Report {
    let r = run(&Params { wire, players, secs: 120.0, interest: InterestLimits::default() });
    eprintln!("{r}");
    r
}

#[test]
fn the_server_stays_within_its_efficiency_budget() {
    let _alone = alone();
    // Players, then the most of: bytes out and datagrams out per player per second, heap per player joined and at the
    // peak on top, allocations per step (each about a tenth over what it takes), microseconds of CPU per step on average
    // (about six times).
    for (players, bytes, dgrams, joined, peak, allocs, cpu) in BUDGET {
        let full = go(players, Wire::Full);
        let new = go(players, Wire::Compact);
        // The same poses go to the same players: the compact form changes how they travel. The server sees the rounded
        // place, so a sender within a millimetre of a tier's edge may fall on the other side: within half a percent.
        let (a, b) = (full.poses_out_per_player_s, new.poses_out_per_player_s);
        assert!((a - b).abs() <= a * 0.005, "{players} players: {a} full poses a second out, {b} compact");
        assert!(new.bytes_out_per_player_s <= full.bytes_out_per_player_s * 0.55, "{players}: {new:?}");
        assert!(new.bytes_in_per_player_s <= 30.0 * 41.0 + 10.0, "{players}: {new:?}");
        assert!(new.dgrams_out_per_player_s < full.dgrams_out_per_player_s, "{players}: far cars share datagrams");
        assert!(new.bytes_out_per_player_s <= bytes, "{players}: {} bytes a second out", new.bytes_out_per_player_s);
        assert!(new.dgrams_out_per_player_s <= dgrams, "{players}: {} datagrams", new.dgrams_out_per_player_s);
        for r in [&full, &new] {
            assert!(r.heap_join_per_player <= joined, "{players}: {} heap bytes a player", r.heap_join_per_player);
            assert!(r.heap_peak_per_player <= peak, "{players}: {} more at the peak", r.heap_peak_per_player);
            assert!(r.allocs_per_step <= allocs, "{players}: {} allocations a step", r.allocs_per_step);
            if !cfg!(debug_assertions) {
                assert!(r.step_mean_us <= cpu, "{players}: {} us of CPU a step", r.step_mean_us);
            }
        }
    }
}

const BUDGET: [(usize, f64, f64, f64, f64, f64, f64); 3] = [
    (16, 4_300.0, 100.0, 2_300.0, 5_100.0, 265.0, 100.0),
    (64, 11_000.0, 207.0, 1_800.0, 5_000.0, 1_530.0, 700.0),
    (256, 11_100.0, 65.0, 1_700.0, 14_900.0, 6_000.0, 5_500.0),
];

/// At every frame rate a player sees the others with compact poses as with full ones: as far behind, as near their
/// road, as smooth, as soon.
#[test]
fn compact_poses_look_the_same_at_every_frame_rate() {
    let _alone = alone();
    for fps in [30, 60, 120, 200] {
        let (full, new) = (fidelity(Wire::Full, 16, fps, 30.0), fidelity(Wire::Compact, 16, fps, 30.0));
        eprintln!("{fps} fps, full\n{full}\n{fps} fps, compact\n{new}");
        let tiers = |f: &Fidelity| [f.near, f.mid, f.far];
        for (name, (a, b)) in ["near", "mid", "far"].iter().zip(tiers(&full).into_iter().zip(tiers(&new))) {
            let what = format!("{fps} fps, {name}: {a:?} full, {b:?} compact");
            assert!(a.frames > 1000 && b.frames > 1000, "{what}");
            let Seen { behind_m, off_path_m, off_path_max_m, jerk_max_m, .. } = b;
            assert!(off_path_m <= a.off_path_m + 0.002 && off_path_max_m <= a.off_path_max_m + 0.08, "{what}");
            assert!(jerk_max_m <= a.jerk_max_m * 1.1, "{what}");
            // Cars move 25 to 45 m/s: 5 cm is under 2 ms. Only cars past 1 km are ever held.
            let later = if *name == "far" { 0.2 } else { 0.05 };
            assert!(behind_m <= a.behind_m + later, "{what}");
        }
        assert!(new.first_ms <= full.first_ms + 1.0, "{fps}: {} ms, {} before", new.first_ms, full.first_ms);
    }
}
