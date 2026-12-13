use super::*;
use crate::runs::format::Line;

use crate::runs::fixtures::sprint as lines;

pub(crate) fn text(l: &[Line]) -> String {
    l.iter().map(|l| l.write() + "\n").collect()
}

fn rec(l: &[Line]) -> Recording {
    Recording::read(&text(l))
}

#[test]
fn two_runs_compare_by_time_figures_sectors_and_line() {
    let a = rec(&lines(20.0, 0.0, 9));
    let b = rec(&lines(25.0, 3.0, 9));
    let c = compare(&a, &b).unwrap();
    let row = |id: &str| c.rows.iter().find(|r| r.id == id).unwrap().clone();
    assert!((row("run_time").a - 9.0).abs() < 1e-3 && (row("run_time").b - 7.2).abs() < 1e-3, "{:?}", c.rows);
    assert_eq!(row("run_time").tone(), crate::bench::Tone::Better, "a shorter time is better");
    assert!(row("run_top_mph").b > row("run_top_mph").a);
    assert_eq!(c.sectors.len(), 3, "two checkpoints and the finish");
    assert!(c.sectors.iter().all(|s| s.b < s.a), "{:?}", c.sectors);
    let swerved = compare(&a, &rec(&lines(20.0, 3.0, 9))).unwrap();
    assert!((swerved.apart_max - 3.0).abs() < 0.05, "the swerve is 3 m: {}", swerved.apart_max);
    assert!(c.parting.hash_tick.is_some(), "different hashes part at once");
    let felt: Vec<&str> = c.changed().iter().map(|r| r.id).collect();
    assert!(felt.contains(&"run_time") && swerved.changed().iter().any(|r| r.id == "apart_max"), "{felt:?}");
    let same = compare(&a, &a).unwrap();
    assert!(same.changed().is_empty() && same.sectors_changed().is_empty(), "a run against itself changes nothing");
    assert_eq!(same.parting.hash_tick, None);
}

#[test]
fn a_run_without_a_car_does_not_compare() {
    assert!(compare(&Recording::default(), &rec(&lines(20.0, 0.0, 3))).is_none());
}

/// A stand-in for the game: copies the run it is told to replay to the stream file (the replay of a run is the run), or
/// another file beside it (`<run>.at<fps>`) at the rate that has one.
#[cfg(unix)]
fn stand_in(dir: &Path) -> std::path::PathBuf {
    let p = dir.join("game");
    ob_testkit::write_script(
        &p,
        "#!/bin/sh\nwhile [ $# -gt 0 ]; do case $1 in --replay) run=$2;; --replay-fps) fps=$2;; --stream) out=$2;; esac; shift; done\nif [ -f \"$run.at$fps\" ]; then cp \"$run.at$fps\" \"$out\"; else cp \"$run\" \"$out\"; fi\n",
    );
    p
}

#[cfg(unix)]
#[test]
fn a_run_compares_identically_at_every_rate_or_the_proof_says_where_not() {
    let d = ob_testkit::Scratch::new("bench-runs-proof");
    let dir = d.path();
    let (a, b) = (dir.join("a.obrun"), dir.join("b.obrun"));
    std::fs::write(&a, text(&lines(20.0, 0.0, 9))).unwrap();
    std::fs::write(&b, text(&lines(25.0, 3.0, 9))).unwrap();
    let exe = stand_in(dir);
    let go = |cancel: &std::sync::atomic::AtomicBool, seen: &mut Vec<u32>| {
        proof(&exe, dir, Path::new("/m/map.obmap"), &a, &b, &dir.join("work"), cancel, |f| seen.push(f))
    };
    let mut seen = Vec::new();
    let p = go(&std::sync::atomic::AtomicBool::new(false), &mut seen);
    assert_eq!(p, Proof::Identical { rates: RATES.to_vec() }, "{p:?}");
    assert_eq!(seen, RATES, "every rate was replayed, in order");
    // At 120 frames a second A's replay is another run: the proof names the rate.
    std::fs::write(dir.join("a.obrun.at120"), text(&lines(21.0, 0.0, 9))).unwrap();
    let p = go(&std::sync::atomic::AtomicBool::new(false), &mut Vec::new());
    assert!(matches!(&p, Proof::Differs { fps: 120, .. }), "{p:?}");
    // Cancelled before the first replay.
    let p = go(&std::sync::atomic::AtomicBool::new(true), &mut Vec::new());
    assert!(matches!(p, Proof::Cannot(_)));
    // No game.
    let p = proof(Path::new("/nonexistent/game"), dir, Path::new("/m"), &a, &b, &dir.join("w2"), &std::sync::atomic::AtomicBool::new(false), |_| {});
    assert!(matches!(p, Proof::Cannot(_)), "{p:?}");
}

#[test]
fn the_comparison_is_the_same_whatever_rate_the_frames_were_taken_at() {
    // Replays at the four rates hold the same ticks: the game steps at 1/60 s whatever it draws. Frames between
    // ticks are not records, so the recordings are the same and so is every figure.
    let (a, b) = (rec(&lines(20.0, 0.0, 6)), rec(&lines(23.0, 2.0, 6)));
    let base = compare(&a, &b).unwrap();
    let replays: Vec<_> = RATES.iter().map(|f| (*f, a.clone(), b.clone())).collect();
    assert_eq!(proof_of(&base, &replays), Proof::Identical { rates: RATES.to_vec() });
    let mut off = b.clone();
    off.frames.truncate(off.frames.len() / 2);
    let replays = vec![(30, a.clone(), b.clone()), (60, a.clone(), off)];
    assert!(matches!(proof_of(&base, &replays), Proof::Differs { fps: 60, .. }));
}
