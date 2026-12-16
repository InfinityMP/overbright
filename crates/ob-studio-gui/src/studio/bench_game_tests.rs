//! Run compare on the real game (needs the player's game files and the built game program): two runs are recorded
//! by the real game, headless, from a driver's inputs; the Bench's "Check at every frame rate" replays both at 30, 60,
//! 120 and 200 frames a second and proves the comparison the same.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use ob_map::tools::map::format::{CustomRace, MapMod, RaceKind};
use ob_map::tools::map::sim::format::{Line, SCHEMA_INPUTS};
use ob_studio::bench_runs::{self, Proof};
use ob_studio::runs::format::Header;
use ob_studio::runs::replay;

use super::{Env, Page, Start, View};
use crate::studio::shot::raw_input;

/// The game program the tests start: `OB_GAME_EXE`, else the one built beside the test programs.
fn game_exe() -> PathBuf {
    let exe = std::env::var_os("OB_GAME_EXE").filter(|p| !p.is_empty()).map(PathBuf::from).unwrap_or_else(|| {
        let me = std::env::current_exe().expect("the test program's path");
        me.parent().and_then(Path::parent).expect("the target folder").join(if cfg!(windows) { "game.exe" } else { "game" })
    });
    assert!(exe.is_file(), "the game program {} is not built: `cargo build --bins --features dev-harness` first (the replay flags are the developer harness's), or set OB_GAME_EXE", exe.display());
    exe
}

/// A mod with one sprint on the first career sprint's track, over its first three checkpoints (the race the game's
/// own tests drive).
fn sprint_mod(root: &Path) -> MapMod {
    let career = ob_menus::frontend::career::CareerData::load(root).unwrap();
    let event = career
        .events
        .iter()
        .find(|e| e.kind == ob_menus::frontend::career::EventKind::Sprint && e.races.first().is_none_or(|r| r.1 & 1 == 0))
        .expect("a career sprint");
    let number = event.races.first().map_or(event.track, |r| r.0);
    let native = ob_map::frontend::career::load_route(root, &career.tracks[&number], false).unwrap();
    let mut race = CustomRace::new("short", number, RaceKind::Sprint);
    race.checkpoints = native.checkpoints[..3].to_vec();
    MapMod { name: "Bench runs".into(), races: vec![race], ..Default::default() }
}

/// What a driver's hands did, tick by tick: the throttle on from the start, the wheel swung `swing` of full lock. The
/// header says what a recording of the game's own says (the build, the inputs, the hash of the gameplay data of the
/// mod `map` alone: the game refuses to re-simulate a run whose header does not match what it runs).
fn driver(track: u16, swing: f32, map: &MapMod) -> String {
    let mut lines = ob_studio::runs::fixtures::sprint(20.0, 0.0, 24);
    for l in &mut lines {
        match l {
            Line::Header(h) => {
                h.race = "short".into();
                h.track = track;
                h.seed = 5;
                h.schema = SCHEMA_INPUTS.into();
                h.car = "240SX".into();
                h.build = ob_map::tools::map::sim::portable::build().into();
                h.inputs = true;
                h.data = ob_assets::mod_packs::gameplay::data_hash_of(&[("bench-runs".to_string(), map.clone())], &[]);
            }
            Line::Input(i) => {
                let t = i.tick as f32 / 60.0;
                i.throttle = if t > 3.0 { 1.0 } else { 0.0 };
                i.steer = swing * (t * 0.8).sin();
            }
            _ => {}
        }
    }
    lines.iter().map(|l| l.write() + "\n").collect()
}

/// The real game's own recording of `script`: the game replays the inputs headless at 60 frames a second and writes
/// the run it drove (its poses, state hashes and inputs, from the game's own simulation).
fn record(exe: &Path, root: &Path, map_file: &Path, script: &str, into: &Path, name: &str) -> String {
    let src = into.join(format!("{name}.script"));
    let out = into.join(format!("{name}.run"));
    std::fs::write(&src, script).unwrap();
    let header: Header = replay::replayable(script).expect("the script is a complete run with inputs");
    let mut cmd = Command::new(exe);
    cmd.args(replay::args(map_file, &header, &src, 60, &out))
        .env("NFSU2_ROOT", root)
        .env("NFSU2_HEADLESS_ONLY", "1")
        .env("NFSU2_AUDIO_HOST", "none")
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    ob_core::cache::pass_to_child(&mut cmd);
    let done = cmd.output().expect("start the game");
    assert!(
        done.status.success(),
        "the game recorded {name}: {}: {}",
        done.status,
        String::from_utf8_lossy(&done.stderr).lines().rev().take(6).collect::<Vec<_>>().join(" | ")
    );
    std::fs::read_to_string(&out).unwrap()
}

/// The fixture mod: its map file, and the two runs the real game recorded (the fast one driving straight, the other
/// weaving), in the mod's runs folder.
struct Fixture {
    map_file: PathBuf,
    runs: PathBuf,
}

fn fixture(root: &Path, exe: &Path, at: &Path) -> Fixture {
    let mods = at.join("maps");
    let map = sprint_mod(root);
    let track = map.races[0].track;
    let map_file = ob_map::tools::map::store::save(&mods, "bench-runs", &map).unwrap();
    // The mod as the game reads it back from its file (what the header's data hash is made of).
    let map = ob_map::tools::map::store::read_file(&map_file).unwrap();
    let runs = ob_map::tools::map::store::editor_dir(&mods, "bench-runs").join("runs");
    std::fs::create_dir_all(&runs).unwrap();
    let work = at.join("work");
    std::fs::create_dir_all(&work).unwrap();
    for (name, swing) in [("straight", 0.0), ("weaving", 0.5)] {
        let run = record(exe, root, &map_file, &driver(track, swing, &map), &work, name);
        std::fs::write(runs.join(format!("{name}.obrun")), run).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    Fixture { map_file, runs }
}

fn draw(p: &mut Page, ctx: &egui::Context, env: &Env, time: f64) {
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0));
    let mut raw = raw_input((1280, 800), 1.0, 1, vec![]);
    raw.time = Some(time);
    let mut out = ctx.run_ui(raw, |ui| {
        p.draw(ui, inner, true, super::Source { env: env.clone(), has_mod: true, ..Default::default() });
    });
    out.textures_delta.clear();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn two_runs_the_real_game_recorded_compare_identically_at_every_frame_rate() {
    let root = crate::testkit::game_root();
    let exe = game_exe();
    let d = ob_testkit::Scratch::new("bench-runs-real");
    let fx = fixture(&root, &exe, d.path());
    // A copy for the shot's folder, when asked (the developer's picture of the view with data).
    if let Some(out) = std::env::var_os("OB_BENCH_FIXTURE_OUT").filter(|p| !p.is_empty()) {
        let to = PathBuf::from(out).join("maps");
        let _ = std::fs::remove_dir_all(&to);
        for rel in ["bench-runs/map.obmap", "bench-runs/.editor/runs/straight.obrun", "bench-runs/.editor/runs/weaving.obrun"] {
            let (from, dest) = (d.path().join("maps").join(rel), to.join(rel));
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::fs::copy(from, dest).unwrap();
        }
    }
    // What the real game recorded is a real drive: the car moved, and the two runs are not the same drive.
    let read = |n: &str| ob_studio::runs::record::Recording::read(&std::fs::read_to_string(fx.runs.join(format!("{n}.obrun"))).unwrap());
    let (a, b) = (read("straight"), read("weaving"));
    let base = bench_runs::compare(&a, &b).expect("two runs to compare");
    assert!(base.a.top_mph > 10.0 && base.b.top_mph > 10.0 && base.a.distance_m > 50.0, "{:?} {:?}", base.a.top_mph, base.a.distance_m);
    assert!(base.apart_max > 0.5, "the weaving run drove another line: {} m", base.apart_max);
    assert!(base.parting.hash_tick.is_some(), "the game's state hashes part");
    eprintln!(
        "recorded by the game: {} ticks, top {:.1} / {:.1} mph, {:.0} / {:.0} m, the lines {:.2} m apart at most, parting at tick {:?}",
        a.frames.len(),
        base.a.top_mph,
        base.b.top_mph,
        base.a.distance_m,
        base.b.distance_m,
        base.apart_max,
        base.parting.hash_tick
    );

    // Through the Bench, as its key does: both runs replayed at every rate, and the comparison the same.
    let mut p = Page::new();
    p.spin = false;
    p.view = View::Runs;
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let env = Env { runs_dir: Some(fx.runs.clone()), exe: exe.clone(), game_root: Some(root.clone()), ..Default::default() };
    p.env = env.clone();
    draw(&mut p, &ctx, &env, 0.0);
    p.go_key(Start::Prove);
    assert_eq!(p.take_start(), Some(Start::Prove));
    p.begin(Start::Prove, &ctx, Some(fx.map_file.clone()));
    assert!(p.note.is_none(), "{:?}", p.note);
    let mut proof = None;
    for i in 0..60_000 {
        draw(&mut p, &ctx, &env, f64::from(i) / 60.0);
        if let Some(found) = p.runs.proof.clone() {
            proof = Some(found);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let proof = proof.expect("the check ended");
    assert_eq!(proof, Proof::Identical { rates: vec![30, 60, 120, 200] }, "{proof:?}");

    // A control: one position of the first run's record edited, so what the game replays no longer matches it.
    let (pa, pb) = (fx.runs.join("straight.obrun"), fx.runs.join("weaving.obrun"));
    let text = std::fs::read_to_string(&pa).unwrap();
    let edited = text
        .lines()
        .map(|l| {
            if l.starts_with("F 300 ") {
                let mut w: Vec<String> = l.split(' ').map(String::from).collect();
                // The first car is the player: `F tick time id kind x y z …`.
                w[6] = "1000.00".into();
                w.join(" ")
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert_ne!(edited, text, "a line was edited");
    let bad = d.path().join("edited.obrun");
    std::fs::write(&bad, edited).unwrap();
    let work = d.path().join("control");
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let found = bench_runs::proof(&exe, &root, &fx.map_file, &bad, &pb, &work, &cancel, |_| {});
    assert!(matches!(found, Proof::Differs { fps: 30, .. }), "the edited record is told apart: {found:?}");
}
