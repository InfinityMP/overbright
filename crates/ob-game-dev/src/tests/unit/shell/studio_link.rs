//! `shell::studio_link`'s unit tests (were `crates/ob-game/src/shell/studio_link.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::shell::studio_link::*;
use ob_map::tools::map::link;
use ob_map::tools::map::link::Command;
use ob_map::tools::map::link::Op;

fn send(dir: &std::path::Path, seq: u64, op: Op) {
    link::write_command(dir, &Command { seq, op, aim: None, focus: None }).unwrap();
    std::thread::sleep(POLL + std::time::Duration::from_millis(20));
}

/// A run over its memory cap says so over the link and ends; under it (or with no cap) it goes on.
#[test]
fn a_run_over_its_memory_cap_stops_and_says_so() {
    let d = std::env::temp_dir().join(format!("ob-link-cap-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut l = Link::new(d.clone()).with_cap(Some(1_000_000));
    l.cap.as_mut().unwrap().1 -= std::time::Duration::from_secs(2);
    assert!(!l.poll_headless(), "far under a cap of a million MiB");
    let mut l = Link::new(d.clone()).with_cap(Some(1));
    l.cap.as_mut().unwrap().1 -= std::time::Duration::from_secs(2);
    if resident_bytes().is_some() {
        assert!(l.poll_headless(), "over a 1 MiB cap");
        let g = link::read_state(&d).unwrap();
        assert!(!g.ok && g.note.contains("cap"), "{g:?}");
    }
    let mut l = Link::new(d.clone());
    assert!(!l.poll_headless(), "no cap, no stop");
    let _ = std::fs::remove_dir_all(&d);
}

/// The opt-in probe: asked, the run writes what it loaded; nothing is written otherwise.
#[test]
fn the_run_says_what_it_loaded_only_when_asked() {
    let d = std::env::temp_dir().join(format!("ob-link-loaded-run-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut l = Link::new(d.clone());
    send(&d, 1, Op::Probe);
    assert!(!l.poll_headless());
    assert!(link::read_loaded(&d).is_none(), "a probe does not write it");
    send(&d, 2, Op::Loaded);
    assert!(!l.poll_headless());
    assert!(link::read_state(&d).unwrap().ok);
    assert!(link::read_loaded(&d).is_some(), "asked, written");
    let _ = std::fs::remove_dir_all(&d);
}

/// A headless run answers a probe at once, says it cannot start over,
/// and ends on a stop; each command is dealt with once.
#[test]
fn a_simulation_answers_probes_and_stops() {
    let d = std::env::temp_dir().join(format!("ob-link-headless-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut l = Link::new(d.clone());
    assert_eq!(link::read_state(&d).unwrap().seq, 0, "alive before any command");
    std::thread::sleep(POLL + std::time::Duration::from_millis(20));
    assert!(!l.poll_headless(), "nothing sent");
    send(&d, 1, Op::Probe);
    assert!(!l.poll_headless());
    let g = link::read_state(&d).unwrap();
    assert_eq!((g.seq, g.ok), (1, true), "probed: answered");
    assert!(g.turns >= 2, "the loop's turns are said: {}", g.turns);
    send(&d, 2, Op::Apply);
    assert!(!l.poll_headless(), "a simulation is not started over");
    let g = link::read_state(&d).unwrap();
    assert_eq!((g.seq, g.ok), (2, false));
    assert!(g.note.contains("simulation"), "{}", g.note);
    send(&d, 2, Op::Stop);
    assert!(!l.poll_headless(), "a command number is dealt with once");
    send(&d, 3, Op::Stop);
    assert!(l.poll_headless(), "stop ends the run");
    assert_eq!(link::read_state(&d).unwrap().seq, 3);
    let _ = std::fs::remove_dir_all(&d);
}
