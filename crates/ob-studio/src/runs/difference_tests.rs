use ob_map::tools::map::sim::format::{Line, StateHash};

use super::*;
use crate::runs::fixtures::sprint;

/// The run of [`sprint`] (20 m/s, 6 s, with inputs and the hash of every tick) with `edit` applied to its lines and
/// the hash made a root over the world that follows the records.
fn run(edit: impl Fn(&mut Line)) -> Recording {
    let mut r = Recording::default();
    for mut l in sprint(20.0, 0.0, 6) {
        if let Line::Hash { tick, root, .. } = &mut l {
            *root = Some(*tick * 7);
        }
        edit(&mut l);
        r.push(l);
    }
    r
}

fn at<'a>(d: &'a RunDifference, part: &str, field: &str) -> &'a Change {
    d.changes
        .iter()
        .find(|c| c.part.starts_with(part) && c.field == field)
        .unwrap_or_else(|| panic!("{part} {field} in {:?}", d.changes))
}

#[test]
fn two_identical_runs_report_no_difference() {
    let d = runs(&run(|_| {}), &run(|_| {}));
    assert!(d.same(), "{d:?}");
    assert_eq!((d.tick, d.hash_tick, d.parts_at()), (None, None, None));
    assert!(d.changes.is_empty() && d.hashes_compared > 0 && d.whole_world);
}

#[test]
fn an_input_changed_at_one_tick_is_named_at_that_tick() {
    let b = run(|l| {
        if let Line::Input(i) = l
            && i.tick == 100
        {
            i.throttle = 0.5;
        }
    });
    let d = runs(&run(|_| {}), &b);
    assert_eq!(d.tick, Some(100));
    assert_eq!(d.changes.len(), 1, "{:?}", d.changes);
    let c = at(&d, "Your input", "throttle");
    assert_eq!((c.a.as_str(), c.b.as_str()), ("1", "0.5"));
    assert!((d.time.unwrap() - 100.0 / 60.0).abs() < 1e-5);
    assert!(!d.hidden());
}

#[test]
fn a_planted_car_field_is_named_with_the_car_and_the_first_tick_it_shows() {
    // From tick 300 on the car is 3 m to the side, and its speed differs from tick 310: tick 300 is the answer, with
    // the position's y alone.
    let b = run(|l| {
        if let Line::Frame(f) = l
            && f.tick >= 300
        {
            f.cars[0].position.y = 3.0;
            if f.tick >= 310 {
                f.cars[0].speed = 19.0;
            }
        }
    });
    let d = runs(&run(|_| {}), &b);
    assert_eq!(d.tick, Some(300));
    assert_eq!(d.changes.len(), 1, "{:?}", d.changes);
    let c = at(&d, "Car 0 (", "position y");
    assert_eq!((c.a.as_str(), c.b.as_str()), ("0", "3"));
    let back = runs(&b, &run(|_| {}));
    assert_eq!(back.tick, Some(300), "the other way round");
}

#[test]
fn a_changed_event_is_named_with_its_kind() {
    let b = run(|l| match l {
        Line::Event(e) if e.kind == ob_map::tools::map::sim::format::EventKind::Checkpoint && e.checkpoint == 2 => {
            e.value = 9.0
        }
        _ => {}
    });
    let d = runs(&run(|_| {}), &b);
    assert!(d.tick.is_some_and(|t| t > 0));
    assert!(d.changes.iter().all(|c| c.part == "Events"), "{:?}", d.changes);
    assert_eq!(d.changes[0].field, "Checkpoint");
}

#[test]
fn a_difference_only_the_state_hash_sees_is_a_hidden_one_with_its_tick() {
    let b = run(|l| {
        if let Line::Hash { tick, root, .. } = l
            && *tick >= 200
        {
            *root = Some(*tick * 7 + 1);
        }
    });
    let d = runs(&run(|_| {}), &b);
    assert_eq!((d.tick, d.hash_tick), (None, Some(200)));
    assert!(d.hidden() && !d.same() && d.changes.is_empty());
    assert_eq!(d.parts_at(), Some(200));
    assert!(d.time.is_some());
}

#[test]
fn a_run_that_stops_early_differs_where_it_stops() {
    let mut short = Recording::default();
    for l in sprint(20.0, 0.0, 6) {
        let past = match &l {
            Line::Frame(f) => f.tick >= 120,
            Line::Input(i) => i.tick >= 120,
            Line::Hash { tick, .. } => *tick >= 120,
            _ => false,
        };
        if !past {
            short.push(l);
        }
    }
    let d = runs(&run(|_| {}), &short);
    assert_eq!(d.tick, Some(120), "{d:?}");
    assert!(d.changes.iter().any(|c| c.a == "goes on" && c.b == "ends before"), "{:?}", d.changes);
}

#[test]
fn the_older_cars_only_hash_is_compared_when_a_run_has_no_root() {
    let b = run(|l| {
        if let Line::Hash { tick, hash, root } = l {
            *root = None;
            if *tick == 50 {
                *hash = StateHash(1);
            }
        }
    });
    let d = runs(
        &run(|l| {
            if let Line::Hash { root, .. } = l {
                *root = None;
            }
        }),
        &b,
    );
    assert_eq!(d.hash_tick, Some(50));
    assert!(!d.whole_world);
}

#[test]
fn a_0_11_root_is_not_compared_with_the_world_root_and_the_report_says_so() {
    use ob_map::tools::map::sim::format::{RootKind, SCHEMA_ROOT, SCHEMA_ROOT_011};
    let with = |schema: &'static str, salt: u64| {
        move |l: &mut Line| match l {
            Line::Header(h) => h.schema = schema.into(),
            Line::Hash { tick, root, .. } => *root = Some(*tick * 7 + salt),
            _ => {}
        }
    };
    let (old, new) = (run(with(SCHEMA_ROOT_011, 1)), run(with(SCHEMA_ROOT, 0)));
    assert_eq!((old.root_kind(), new.root_kind()), (RootKind::Game011, RootKind::World));
    let d = runs(&old, &new);
    assert!(d.same() && !d.whole_world, "the roots of two definitions differ by nature: {d:?}");
    assert_eq!(d.roots_unlike, Some((RootKind::Game011, RootKind::World)));
    assert!(
        lines("a", "b", &d).iter().any(|l| l.contains("the 0.11 root hash (ob.run/1.4)")),
        "{:?}",
        lines("a", "b", &d)
    );
    // Two runs of one definition compare their roots as before.
    let d = runs(&run(with(SCHEMA_ROOT, 0)), &run(with(SCHEMA_ROOT, 1)));
    assert!(d.whole_world && d.hash_tick.is_some() && d.roots_unlike.is_none(), "{d:?}");
}

#[test]
fn state_fields_are_named_with_their_part_of_the_world() {
    let all = vec![
        ob_world::FieldDifference { path: "world.race.me.state.position[1]".into(), a: "2.0".into(), b: "2.25".into() },
        ob_world::FieldDifference { path: "world.rng".into(), a: "7".into(), b: "8".into() },
        ob_world::FieldDifference { path: "clock.carry".into(), a: "0".into(), b: "1".into() },
    ];
    let d = from_fields(&all);
    assert_eq!(d.total, 3);
    assert_eq!((d.changes[0].part.as_str(), d.changes[0].field.as_str()), ("World: race", "me.state.position[1]"));
    assert_eq!(d.changes[1].part, "World: random numbers");
    assert_eq!(d.changes[2].part, "Frame clock: carry");
}

#[test]
fn a_file_that_is_no_state_file_is_refused_in_words() {
    let dir = std::env::temp_dir().join(format!("ob-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("x.state");
    std::fs::write(&f, b"not a state").unwrap();
    let e = states(&f, &f).unwrap_err();
    assert!(e.contains("no usable state file"), "{e}");
    assert!(states(&dir.join("none.state"), &f).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
