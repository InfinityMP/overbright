use super::*;
use std::sync::atomic::AtomicBool;

fn manifest(id: &str) -> String {
    format!(
        "format = 2\nkind = \"mod\"\nid = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"world\"]\naffects_play = true\n"
    )
}

fn race_map(track: u16) -> String {
    use ob_map::tools::map::format::{CustomRace, MapMod, RaceKind};
    let race = CustomRace::new("sprint", track, RaceKind::Sprint);
    MapMod { name: "m".into(), races: vec![race], ..Default::default() }.write()
}

/// Eight packs m1..m8 in the player's folder, all on (the strongest first in `order.txt`); `odd` gets `f(pack dir)`.
fn eight(root: &Path, odd: &str, f: impl Fn(&Path)) -> PathBuf {
    let mods = root.join("player").join("mods");
    let mut order = String::from("# Overbright mods v1\n");
    for i in (1..=8).rev() {
        let id = format!("m{i}");
        let d = mods.join(&id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("pack.toml"), manifest(&id)).unwrap();
        std::fs::write(d.join("map.obmap"), race_map(4001)).unwrap();
        if id == odd {
            f(&d);
        }
        order += &format!("{id}\n");
    }
    std::fs::write(mods.join("order.txt"), order).unwrap();
    mods
}

fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    fn walk(d: &Path, root: &Path, v: &mut Vec<(String, Vec<u8>)>) {
        let mut es: Vec<_> = std::fs::read_dir(d).unwrap().flatten().collect();
        es.sort_by_key(|e| e.file_name());
        for e in es {
            let p = e.path();
            if p.is_dir() {
                walk(&p, root, v);
            } else {
                v.push((p.strip_prefix(root).unwrap().display().to_string(), std::fs::read(&p).unwrap()));
            }
        }
    }
    walk(dir, dir, &mut v);
    v
}

fn ids(n: usize) -> Vec<String> {
    (1..=n).map(|i| format!("m{i}")).collect()
}

struct Needs(Vec<&'static str>);

impl Probe for Needs {
    fn test(&mut self, on: &[String]) -> Result<Outcome, String> {
        Ok(if self.0.iter().all(|n| on.iter().any(|o| o == n)) { Outcome::Bad("it breaks".into()) } else { Outcome::Good })
    }
}

fn run(all: &[String], p: &mut dyn Probe) -> (Found, Vec<Step>) {
    let mut steps = Vec::new();
    let f = find(all, p, &AtomicBool::new(false), &mut |s| steps.push(s.clone()));
    (f, steps)
}

#[test]
fn any_one_of_eight_mods_is_named_within_the_estimate() {
    let all = ids(8);
    for bad in &all {
        let (f, steps) = run(&all, &mut Needs(vec![Box::leak(bad.clone().into_boxed_str())]));
        match f {
            Found::Culprit { mods, trials, .. } => {
                assert_eq!(mods, [bad.clone()]);
                assert_eq!(trials, steps.len());
                assert!(trials <= estimate(8), "{trials} trials for {bad}");
            }
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn a_problem_that_needs_two_mods_names_both() {
    let all = ids(8);
    for pair in [vec!["m2", "m6"], vec!["m1", "m2"], vec!["m7", "m8"], vec!["m3", "m4"]] {
        let (f, _) = run(&all, &mut Needs(pair.clone()));
        let Found::Culprit { mut mods, .. } = f else { panic!("{f:?}") };
        mods.sort();
        assert_eq!(mods, pair);
    }
}

#[test]
fn a_problem_not_from_the_mods_is_said_so_and_a_search_can_be_stopped() {
    let all = ids(4);
    assert!(matches!(run(&all, &mut Needs(vec!["m9"])).0, Found::NotFromMods(_)), "never shows");
    struct Always;
    impl Probe for Always {
        fn test(&mut self, _: &[String]) -> Result<Outcome, String> {
            Ok(Outcome::Bad("x".into()))
        }
    }
    assert!(matches!(run(&all, &mut Always).0, Found::NotFromMods(w) if w.contains("no mod")));
    assert!(matches!(run(&[], &mut Always).0, Found::NotFromMods(_)));
    let cancel = AtomicBool::new(false);
    let mut p = Needs(vec!["m3"]);
    let f = find(&all, &mut p, &cancel, &mut |s| {
        if s.n == 2 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert_eq!(f, Found::Cancelled);
    struct Fails;
    impl Probe for Fails {
        fn test(&mut self, _: &[String]) -> Result<Outcome, String> {
            Err("no game".into())
        }
    }
    assert_eq!(run(&all, &mut Fails).0, Found::Failed("no game".into()));
}

#[test]
fn the_temporary_stack_has_the_asked_mods_and_the_players_folder_is_untouched() {
    let d = ob_testkit::Scratch::new("bisect-stack");
    let mods = eight(d.path(), "m1", |_| {});
    let before = snapshot(&mods);
    assert_eq!(stack_of(&mods), ids(8), "weakest first");
    let t = TempStack::build(&mods, &d.path().join("work"), &["m3".into(), "m5".into()]).unwrap();
    let order = std::fs::read_to_string(t.mods().join("order.txt")).unwrap();
    let on: Vec<&str> = order.lines().filter(|l| !l.starts_with('#') && !l.starts_with('-')).collect();
    assert_eq!(on, ["m5", "m3"], "{order}");
    assert!(order.contains("-m1"), "the others stay listed, off: {order}");
    assert!(t.mods().join("m3").join("pack.toml").is_file() && !t.mods().join("m1").exists());
    assert_eq!(snapshot(&mods), before, "the player's mods are as they were");
}

#[test]
fn a_failing_check_and_a_value_out_of_range_name_the_one_mod() {
    let d = ob_testkit::Scratch::new("bisect-probes");
    let root = d.path();
    // m5 holds residual data, which a mod pack may not.
    let mods = eight(root, "m5", |p| std::fs::create_dir_all(p.join("residual")).unwrap());
    let before = snapshot(&mods);
    let mut p = Check { real_mods: mods.clone(), work: root.join("w1") };
    let (f, steps) = run(&stack_of(&mods), &mut p);
    assert!(matches!(&f, Found::Culprit { mods, what, .. } if mods == &["m5"] && what.contains("m5")), "{f:?}");
    assert!(steps.len() <= estimate(8));
    assert_eq!(snapshot(&mods), before);
    // m3 gives a race on base track 4200, outside the 4000 to 4100 the others use.
    let d2 = ob_testkit::Scratch::new("bisect-range");
    let mods = eight(d2.path(), "m3", |p| std::fs::write(p.join("map.obmap"), race_map(4200)).unwrap());
    let mut p = Range { real_mods: mods.clone(), work: d2.path().join("w"), kind: "race".into(), field: "track".into(), min: 4000.0, max: 4100.0 };
    let (f, _) = run(&stack_of(&mods), &mut p);
    assert!(matches!(&f, Found::Culprit { mods, what, .. } if mods == &["m3"] && what.contains("4200")), "{f:?}");
}

#[cfg(unix)]
#[test]
fn a_crash_in_the_test_game_and_a_run_that_differs_name_the_one_mod() {
    let d = ob_testkit::Scratch::new("bisect-game");
    let root = d.path();
    let mods = eight(root, "m4", |p| std::fs::write(p.join("crash"), "").unwrap());
    // A game that stops without a replay when a pack with a `crash` file is mounted, and replays another run when one
    // with a `drift` file is.
    let exe = root.join("game");
    ob_testkit::write_script(
        &exe,
        "#!/bin/sh\nwhile [ $# -gt 0 ]; do case $1 in --replay) run=$2;; --stream) out=$2;; esac; shift; done\n\
         for p in \"$NFSU2_DATA_DIR\"/mods/*; do\n[ -e \"$p/crash\" ] && exit 3\n[ -e \"$p/drift\" ] && cp \"$run.other\" \"$out\" && exit 0\ndone\ncp \"$run\" \"$out\"\n",
    );
    let run_file = root.join("a.obrun");
    std::fs::write(&run_file, crate::bench_runs::tests::text(&crate::runs::fixtures::sprint(20.0, 0.0, 4))).unwrap();
    std::fs::write(root.join("a.obrun.other"), crate::bench_runs::tests::text(&crate::runs::fixtures::sprint(21.0, 0.0, 4))).unwrap();
    let game = |mods: &Path, ask| Game {
        exe: exe.clone(),
        root: root.to_path_buf(),
        map_file: root.join("map.obmap"),
        run: run_file.clone(),
        real_mods: mods.to_path_buf(),
        work: root.join("gw"),
        fps: 60,
        ask,
    };
    let (f, _) = run(&stack_of(&mods), &mut game(&mods, Ask::Crash));
    assert!(matches!(&f, Found::Culprit { mods, what, .. } if mods == &["m4"] && what.contains("fails")), "{f:?}");
    let d2 = ob_testkit::Scratch::new("bisect-game2");
    let mods = eight(d2.path(), "m7", |p| std::fs::write(p.join("drift"), "").unwrap());
    let (f, _) = run(&stack_of(&mods), &mut game(&mods, Ask::Differs));
    assert!(matches!(&f, Found::Culprit { mods, .. } if mods == &["m7"]), "{f:?}");
}
