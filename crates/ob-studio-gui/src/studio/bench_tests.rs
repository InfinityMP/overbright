//! The Bench workspace: its rows and keys, every view at the window sizes, the launch playing at any frame rate, and
//! the Dyno it hosts (held to the game's range unless the mod opted in). Cars are made in the test; no game files.

use std::sync::Arc;

use ob_asset_format::records as rec;

use super::{Page, Source, TURN_STEP, VIEWS, View};
use crate::studio::data::Ask;
use crate::studio::shot::raw_input;

fn set(r: &mut [u8], key: &str, v: f64) {
    rec::write(rec::field(rec::CAR, key).unwrap(), r, v);
}

fn record(name: &str, k: f64, mass: f64) -> Vec<u8> {
    let mut r = vec![0u8; rec::CAR_SIZE];
    r[..name.len()].copy_from_slice(name.as_bytes());
    set(&mut r, "mass", mass);
    set(&mut r, "aero.drag", 0.0004);
    set(&mut r, "engine.idle_rpm", 900.0);
    set(&mut r, "engine.redline_rpm", 7000.0);
    set(&mut r, "engine.max_rpm", 7600.0);
    for i in 0..9 {
        set(&mut r, &format!("engine.torque.{i}"), (0.18 + 0.02 * i as f64) * k);
    }
    set(&mut r, "gearbox.gears", 5.0);
    for g in 1..=5 {
        set(&mut r, &format!("gearbox.ratio.{g}"), 4.0 - 0.6 * g as f64);
    }
    set(&mut r, "gearbox.final_drive_rear", 3.5);
    set(&mut r, "gearbox.final_drive_front", 3.5);
    set(&mut r, "gearbox.rear_split", 1.0);
    for (i, w) in ["fl", "fr", "rr", "rl"].iter().enumerate() {
        set(&mut r, &format!("wheel.{w}.radius"), 0.32);
        set(&mut r, &format!("wheel.{w}.width"), 0.2);
        set(&mut r, &format!("wheel.{w}.x"), if i < 2 { 1.3 } else { -1.3 });
        set(&mut r, &format!("wheel.{w}.y"), if i == 0 || i == 3 { 0.75 } else { -0.75 });
        set(&mut r, &format!("wheel.{w}.z"), 0.3);
    }
    set(&mut r, "size.length", 4.3);
    set(&mut r, "size.width", 1.8);
    set(&mut r, "size.height", 1.3);
    r
}

fn records() -> Arc<Vec<Vec<u8>>> {
    Arc::new(vec![record("ALPHA", 1.0, 1.3), record("BRAVO", 1.4, 1.1), record("CHARLIE", 1.2, 1.5)])
}

const OVERLAY: &str = "";

fn draw_at(p: &mut Page, ctx: &egui::Context, size: (u32, u32), inner: egui::Rect, time: f64, text: Option<&str>) {
    let mut raw = raw_input(size, 1.0, 1, vec![]);
    raw.time = Some(time);
    let mut out = ctx.run_ui(raw, |ui| {
        p.draw(ui, inner, true, Source { originals: Some(records()), text, has_mod: true, ..Default::default() });
    });
    out.textures_delta.clear();
}

fn page() -> (Page, egui::Context) {
    let ctx = egui::Context::default();
    crate::editor::theme::apply(&ctx);
    let mut p = Page::new();
    p.spin = false;
    (p, ctx)
}

#[test]
fn without_the_game_it_says_so() {
    let (mut p, ctx) = page();
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(800.0, 400.0));
    let mut out = ctx.run_ui(raw_input((1280, 800), 1.0, 1, vec![]), |ui| {
        assert!(p.draw(ui, inner, false, Source::default()).is_none());
    });
    out.textures_delta.clear();
    assert!(p.last.rows.is_empty() && p.last.main.is_none());
}

#[test]
fn keys_change_the_view_the_car_and_the_rows_round_the_ends() {
    let (mut p, ctx) = page();
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(800.0, 400.0));
    draw_at(&mut p, &ctx, (1280, 800), inner, 0.0, None);
    assert_eq!((p.view, p.car.as_deref()), (View::Turntable, Some("ALPHA")));
    // The view row: ← → walk the six views, round the ends.
    for want in [View::Launch, View::Dyno, View::Compare, View::Runs, View::Find, View::Turntable] {
        assert!(p.horizontal(1, false).is_none());
        assert_eq!(p.view, want);
    }
    p.horizontal(-1, false);
    assert_eq!(p.view, View::Find);
    p.view = View::Turntable;
    // The car row.
    assert!(p.step_focus(1));
    p.horizontal(1, false);
    assert_eq!(p.car.as_deref(), Some("BRAVO"));
    p.horizontal(-1, false);
    p.horizontal(-1, false);
    assert_eq!(p.car.as_deref(), Some("CHARLIE"), "round the first car");
    // The turntable row: ← → turn the car by a step and hold it, Enter turns or holds it.
    assert!(p.step_focus(1));
    let a0 = p.angle;
    p.horizontal(1, false);
    assert!((p.angle - a0 - TURN_STEP).abs() < 1e-6 && !p.spin);
    p.activate();
    assert!(p.spin);
    // The compare row: its own original, then every car.
    p.view = View::Compare;
    draw_at(&mut p, &ctx, (1280, 800), inner, 0.1, None);
    p.horizontal(1, false);
    assert_eq!(p.other.as_deref(), Some("ALPHA"));
    p.horizontal(-1, false);
    assert_eq!(p.other, None);
    p.horizontal(-1, false);
    assert_eq!(p.other.as_deref(), Some("CHARLIE"));
    // The table's rows are rows of the focus too, down to the last.
    let n = p.lines();
    assert!(n > 10);
    p.focus_row(n + 5);
    assert_eq!(p.focus, n - 1);
    assert!(!p.step_focus(1));
}

#[test]
fn every_view_fits_at_the_window_sizes() {
    for (size, inner) in [
        ((960, 600), egui::Rect::from_min_size(egui::pos2(76.0, 150.0), egui::vec2(840.0, 300.0))),
        ((1280, 800), egui::Rect::from_min_size(egui::pos2(76.0, 160.0), egui::vec2(1160.0, 500.0))),
        ((1920, 1080), egui::Rect::from_min_size(egui::pos2(76.0, 160.0), egui::vec2(1800.0, 780.0))),
        ((3840, 1080), egui::Rect::from_min_size(egui::pos2(76.0, 160.0), egui::vec2(3700.0, 780.0))),
    ] {
        for v in VIEWS {
            let (mut p, ctx) = page();
            p.view = v;
            for t in 0..3 {
                draw_at(&mut p, &ctx, size, inner, f64::from(t) / 60.0, None);
            }
            for r in p
                .last
                .rows
                .iter()
                .chain(&p.last.main)
                .chain(&p.last.chart)
                .chain(&p.last.hulls)
                .chain(&p.last.table)
                .chain(&p.last.strip)
            {
                assert!(inner.expand(1.0).contains_rect(*r), "{v:?} at {size:?}: {r:?} outside {inner:?}");
            }
            let heads = match v {
                View::Turntable => 5,
                View::Compare | View::Runs => 4,
                _ => 3,
            };
            assert_eq!(p.last.rows.len(), heads, "{v:?}");
            assert_eq!(p.wants.len(), p.wanted_slots(), "{v:?}: the pictures the view asks the stage for");
            match v {
                View::Turntable => assert_eq!(p.last.hulls.len(), 1),
                View::Launch => assert!(p.last.chart.is_some() && p.last.table.len() == 5),
                View::Compare => assert!(p.last.hulls.len() == 2 && p.last.strip.is_some() && !p.last.table.is_empty()),
                View::Dyno | View::Runs => {}
                View::Find => assert!(p.last.chart.is_some() && p.last.strip.is_some()),
            }
        }
    }
}

/// The launch plays at the pace of the window's time: the step shown after the same time is the same at 30, 60, 120
/// and 200 frames a second, with irregular frames and with stalls; the figures it ends on are the same.
#[test]
fn the_launch_shows_the_same_step_at_any_frame_rate_and_ends_on_the_same_figures() {
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(800.0, 400.0));
    let play = |frame_times: &dyn Fn(usize) -> f64, total: f64| {
        let (mut p, ctx) = page();
        p.view = View::Launch;
        draw_at(&mut p, &ctx, (1280, 800), inner, 0.0, None);
        p.run();
        let (mut t, mut i) = (0.0, 0);
        while t + 1e-9 < total {
            t = (t + frame_times(i)).min(total);
            draw_at(&mut p, &ctx, (1280, 800), inner, t, None);
            i += 1;
        }
        (p.steps_shown(), p.last.chart.is_some())
    };
    // Whole 1/60 s steps of the launch's own time (the window's time times three) after 0.5 s and 2 s.
    for total in [0.5, 2.0] {
        let want = play(&|_| 1.0 / 60.0, total).0;
        for ft in [
            Box::new(|_: usize| 1.0 / 30.0) as Box<dyn Fn(usize) -> f64>,
            Box::new(|_| 1.0 / 120.0),
            Box::new(|_| 1.0 / 200.0),
            Box::new(|i| [0.003, 0.017, 0.005, 0.031, 0.008][i % 5]),
            Box::new(|i| if i % 7 == 6 { 0.6 } else { 0.004 }),
        ] {
            assert_eq!(play(&*ft, total).0, want, "{total} s");
        }
        assert!(want.unwrap() > 0);
    }
    // After a run to the end every schedule shows all of the launch.
    for ft in [
        Box::new(|_: usize| 1.0 / 30.0) as Box<dyn Fn(usize) -> f64>,
        Box::new(|i| if i % 3 == 0 { 2.0 } else { 0.01 }),
    ] {
        let (mut p, ctx) = page();
        p.view = View::Launch;
        draw_at(&mut p, &ctx, (1280, 800), inner, 0.0, None);
        p.run();
        let (mut t, mut i) = (0.0, 0);
        while p.running() || i == 0 {
            t += ft(i);
            draw_at(&mut p, &ctx, (1280, 800), inner, t, None);
            i += 1;
            assert!(i < 100_000);
        }
        assert!(!p.running());
    }
}

#[test]
fn the_dyno_inside_the_bench_edits_as_the_data_pages_does_and_holds_the_games_range() {
    let (mut p, ctx) = page();
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0));
    p.view = View::Dyno;
    for t in 0..3 {
        draw_at(&mut p, &ctx, (1280, 800), inner, f64::from(t) / 60.0, Some(OVERLAY));
    }
    assert!(p.dyno.sheet.is_some(), "the dyno has the car");
    // Enter on "Edit the values" goes inside; ↑ makes one step of the focused value, as an edit of the car.
    p.focus = 2;
    assert!(p.activate().is_none() && p.inside);
    match p.vertical(-1, false) {
        Some(Ask::Dyno { edits, label }) => {
            assert_eq!(edits.len(), 1);
            assert!(label.starts_with("ALPHA"), "{label}");
        }
        other => panic!("{other:?}"),
    }
    // A typed value outside the range of the game's own cars is refused with the reason.
    assert!(p.activate().is_none() && p.typing());
    p.editing = Some("99999".into());
    assert!(p.activate().is_none() && p.typing(), "a refusal keeps the text");
    assert!(p.note.as_deref().is_some_and(|n| n.contains("Beyond the original's limits")), "{:?}", p.note);
    // Esc: stop typing, then leave the values.
    assert!(p.back() && !p.typing() && p.inside);
    assert!(p.back() && !p.inside && !p.back());
    // With the mod's opt-in the same value is taken.
    let opted = "schema = \"ob.record-overlay/1.0\"\nkind = \"car\"\nbeyond_limits = true\n";
    for t in 0..3 {
        draw_at(&mut p, &ctx, (1280, 800), inner, 1.0 + f64::from(t) / 60.0, Some(opted));
    }
    assert!(p.dyno.sheet.as_ref().is_some_and(|s| s.beyond), "the opt-in reached the hosted dyno");
}

#[test]
fn the_turntable_asks_for_the_real_car_and_the_mouse_and_rows_orbit_and_zoom_it() {
    let (mut p, ctx) = page();
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(800.0, 400.0));
    draw_at(&mut p, &ctx, (1280, 800), inner, 0.0, None);
    assert_eq!(p.wants.len(), 1);
    assert_eq!(p.wants[0].model, "ALPHA");
    let d0 = p.wants[0].camera.position.length();
    // The zoom row: ← → zoom, Enter takes it back to 100 percent; it stays inside its limits.
    p.focus = 3;
    for _ in 0..20 {
        p.horizontal(1, false);
    }
    assert_eq!(p.zoom, super::MAX_ZOOM);
    p.activate();
    assert_eq!(p.zoom, 1.0);
    p.horizontal(1, false);
    draw_at(&mut p, &ctx, (1280, 800), inner, 0.1, None);
    assert!(p.wants[0].camera.position.length() < d0, "zoomed in: the camera is nearer");
    // Dimensions: a row (and in Compare too).
    p.focus = 4;
    assert!(!p.dims);
    p.activate();
    assert!(p.dims);
    // In Compare each side asks for its own picture; B is the mod's car and A its original.
    p.view = View::Compare;
    draw_at(&mut p, &ctx, (1280, 800), inner, 0.2, None);
    assert_eq!(p.wants.iter().map(|w| w.slot).collect::<Vec<_>>(), vec![0, 1]);
}

// ---- Run compare and Find the broken mod ----------------------------------------------------------------------------

use super::{Env, Start};
use crate::studio::words;
use ob_studio::bench_runs::Proof;
use ob_studio::bisect::Found;

fn run_text(mps: f32, swerve: f32) -> String {
    ob_studio::runs::fixtures::sprint(mps, swerve, 9).iter().map(|l| l.write() + "\n").collect()
}

/// A mod's runs folder with a slow run, a fast run that swerves and a third, newest first by file time.
fn runs_dir(root: &std::path::Path) -> std::path::PathBuf {
    let dir = root.join("runs");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("slow.obrun"), run_text(20.0, 0.0)).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    std::fs::write(dir.join("fast.obrun"), run_text(25.0, 3.0)).unwrap();
    dir
}

fn runs_page(dir: &std::path::Path) -> (Page, egui::Context, Env) {
    let (mut p, ctx) = page();
    p.view = View::Runs;
    let env = Env { runs_dir: Some(dir.to_path_buf()), ..Default::default() };
    p.env = env.clone();
    (p, ctx, env)
}

fn draw_env(p: &mut Page, ctx: &egui::Context, size: (u32, u32), inner: egui::Rect, time: f64, env: &Env) {
    let mut raw = raw_input(size, 1.0, 1, vec![]);
    raw.time = Some(time);
    let mut out = ctx.run_ui(raw, |ui| {
        p.draw(ui, inner, true, Source { env: env.clone(), has_mod: true, ..Default::default() });
    });
    out.textures_delta.clear();
}

#[test]
fn run_compare_without_runs_says_what_is_missing_and_with_two_shows_every_part_at_the_window_sizes() {
    let d = ob_testkit::Scratch::new("bench-runs-view");
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(800.0, 400.0));
    let (mut p, ctx, _) = runs_page(d.path());
    draw_env(&mut p, &ctx, (1280, 800), inner, 0.0, &Env::default());
    assert!(p.last.chart.is_none(), "no mod open: no runs to compare");
    let dir = runs_dir(d.path());
    let env = Env { runs_dir: Some(dir.clone()), ..Default::default() };
    for (size, inner) in [
        ((960, 600), egui::Rect::from_min_size(egui::pos2(76.0, 150.0), egui::vec2(840.0, 300.0))),
        ((1280, 800), egui::Rect::from_min_size(egui::pos2(76.0, 160.0), egui::vec2(1160.0, 500.0))),
        ((1920, 1080), egui::Rect::from_min_size(egui::pos2(76.0, 160.0), egui::vec2(1800.0, 780.0))),
        ((3840, 1080), egui::Rect::from_min_size(egui::pos2(76.0, 160.0), egui::vec2(3700.0, 780.0))),
    ] {
        let (mut p, ctx, _) = runs_page(&dir);
        for t in 0..3 {
            draw_env(&mut p, &ctx, size, inner, f64::from(t) / 60.0, &env);
        }
        assert_eq!((p.runs.a.as_deref(), p.runs.b.as_deref()), (Some("slow"), Some("fast")), "the two newest, the older as A");
        let c = p.runs.cmp.as_ref().expect("compared");
        assert!(c.rows.iter().any(|r| r.id == "run_time"));
        for r in p.last.rows.iter().chain(&p.last.chart).chain(&p.last.hulls).chain(&p.last.strip).chain(&p.last.table) {
            assert!(inner.expand(1.0).contains_rect(*r), "at {size:?}: {r:?} outside {inner:?}");
        }
        assert_eq!(p.last.rows.len(), 4);
        assert!(p.last.chart.is_some() && p.last.hulls.len() == 1 && p.last.strip.is_some(), "at {size:?}: {:?}", p.last);
        // The rows of the table are rows of the focus, down to the last.
        let n = p.lines();
        assert_eq!(n, 4 + c.rows.len() + c.sectors.len());
        p.focus_row(n + 3);
        assert_eq!(p.focus, n - 1);
        draw_env(&mut p, &ctx, size, inner, 0.5, &env);
        assert!(!p.last.table.is_empty(), "the focused last row is in view");
    }
}

#[test]
fn the_runs_are_chosen_with_the_arrows_and_the_comparison_is_the_same_at_any_frame_rate() {
    let d = ob_testkit::Scratch::new("bench-runs-rates");
    let dir = runs_dir(d.path());
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0));
    let compared = |ft: &dyn Fn(usize) -> f64| {
        let (mut p, ctx, env) = runs_page(&dir);
        let (mut t, mut i) = (0.0, 0);
        while t < 2.0 {
            t += ft(i);
            draw_env(&mut p, &ctx, (1280, 800), inner, t, &env);
            i += 1;
        }
        p.runs.cmp.clone().unwrap()
    };
    let want = compared(&|_| 1.0 / 60.0);
    for ft in [
        Box::new(|_: usize| 1.0 / 30.0) as Box<dyn Fn(usize) -> f64>,
        Box::new(|_| 1.0 / 120.0),
        Box::new(|_| 1.0 / 200.0),
        Box::new(|i| if i % 7 == 6 { 0.6 } else { 0.004 }),
    ] {
        assert_eq!(compared(&*ft), want);
    }
    // The rows: ← → on Run A and Run B go round the runs, and the comparison follows.
    let (mut p, ctx, env) = runs_page(&dir);
    draw_env(&mut p, &ctx, (1280, 800), inner, 0.0, &env);
    p.focus = 1;
    p.horizontal(1, false);
    assert_eq!(p.runs.a.as_deref(), Some("fast"));
    draw_env(&mut p, &ctx, (1280, 800), inner, 0.1, &env);
    assert!(p.runs.cmp.is_some(), "the same run against itself compares");
    assert!(p.runs.cmp.as_ref().unwrap().changed().is_empty());
}

#[cfg(unix)]
fn stand_in(dir: &std::path::Path, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("game");
    std::fs::write(&p, body).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn wait<T>(p: &mut Page, ctx: &egui::Context, env: &Env, mut done: impl FnMut(&Page) -> Option<T>) -> T {
    let inner = egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0));
    for i in 0..2000 {
        draw_env(p, ctx, (1280, 800), inner, f64::from(i) / 60.0, env);
        if let Some(v) = done(p) {
            return v;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the job did not end");
}

#[cfg(unix)]
#[test]
fn the_rate_check_runs_from_the_row_and_the_key_and_says_identical_or_where_not() {
    let d = ob_testkit::Scratch::new("bench-runs-proof");
    let dir = runs_dir(d.path());
    let exe = stand_in(
        d.path(),
        "#!/bin/sh\nwhile [ $# -gt 0 ]; do case $1 in --replay) run=$2;; --replay-fps) fps=$2;; --stream) out=$2;; esac; shift; done\nif [ -f \"$run.at$fps\" ]; then cp \"$run.at$fps\" \"$out\"; else cp \"$run\" \"$out\"; fi\n",
    );
    let (mut p, ctx, mut env) = runs_page(&dir);
    env.exe = exe;
    env.game_root = Some(d.path().to_path_buf());
    p.env = env.clone();
    draw_env(&mut p, &ctx, (1280, 800), egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0)), 0.0, &env);
    // Enter on the check row asks the window to start it; the window gives the mod's file.
    p.focus = 3;
    p.activate();
    assert_eq!(p.take_start(), Some(Start::Prove));
    p.begin(Start::Prove, &ctx, Some(d.path().join("map.obmap")));
    assert!(p.note.is_none(), "{:?}", p.note);
    assert!(p.runs.job.is_some());
    let proof = wait(&mut p, &ctx, &env, |p| p.runs.proof.clone());
    assert_eq!(proof, Proof::Identical { rates: vec![30, 60, 120, 200] });
    assert!(words::bench_rate_done(&proof).contains("identical at 30, 60, 120, 200 fps"));
    // The key starts it again, and a replay that differs at 120 names the rate.
    std::fs::write(dir.join("slow.obrun.at120"), run_text(21.0, 0.0)).unwrap();
    p.go_key(Start::Prove);
    assert_eq!(p.take_start(), Some(Start::Prove));
    p.begin(Start::Prove, &ctx, Some(d.path().join("map.obmap")));
    let proof = wait(&mut p, &ctx, &env, |p| p.runs.proof.clone());
    assert!(matches!(proof, Proof::Differs { fps: 120, .. }), "{proof:?}");
    // Without the game's folder it says what it needs.
    p.env.game_root = None;
    p.begin(Start::Prove, &ctx, None);
    assert!(p.note.as_deref().is_some_and(|n| n.contains("needs the game")), "{:?}", p.note);
}

fn eight_mods(root: &std::path::Path, residual: &str) -> std::path::PathBuf {
    let mods = root.join("mods");
    let mut order = String::from("# Overbright mods v1\n");
    for i in (1..=8).rev() {
        let id = format!("m{i}");
        let d = mods.join(&id);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("pack.toml"),
            format!("format = 2\nkind = \"mod\"\nid = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"world\"]\naffects_play = true\n"),
        )
        .unwrap();
        if id == residual {
            std::fs::create_dir_all(d.join("residual")).unwrap();
        }
        order += &format!("{id}\n");
    }
    std::fs::write(mods.join("order.txt"), order).unwrap();
    mods
}

fn listing(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            if e.path().is_dir() {
                stack.push(e.path());
            } else {
                v.push((e.path().display().to_string(), std::fs::read(e.path()).unwrap()));
            }
        }
    }
    v.sort();
    v
}

#[test]
fn find_the_broken_mod_names_the_mod_shows_the_trials_and_leaves_the_players_mods_alone() {
    let d = ob_testkit::Scratch::new("bench-find");
    let mods = eight_mods(d.path(), "m6");
    let before = listing(&mods);
    let (mut p, ctx) = page();
    p.view = View::Find;
    let env = Env { mods_dir: mods.clone(), ..Default::default() };
    p.env = env.clone();
    draw_env(&mut p, &ctx, (1280, 800), egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0)), 0.0, &env);
    assert_eq!(p.find.stack.len(), 8);
    // The Find row asks the window to start; with no run needed the check problem starts with the mods alone.
    p.focus = 2;
    p.activate();
    assert_eq!(p.take_start(), Some(Start::Find));
    p.begin(Start::Find, &ctx, None);
    assert!(p.note.is_none(), "{:?}", p.note);
    let found = wait(&mut p, &ctx, &env, |p| p.find.result.clone());
    match &found {
        Found::Culprit { mods, what, trials } => {
            assert_eq!(mods, &["m6"]);
            assert!(what.contains("m6") && *trials >= 3, "{what} {trials}");
        }
        other => panic!("{other:?}"),
    }
    assert!(p.find.steps.len() >= 3 && p.find.steps.iter().any(|s| s.bad) && p.find.steps.iter().any(|s| !s.bad));
    assert!(words::bench_step(1, &["m1".into(), "m2".into()], true).contains("shows the problem"));
    assert_eq!(listing(&mods), before, "the player's mods and their order are as they were");
    // Every size shows the trials and the result inside the window.
    for (size, inner) in [
        ((960, 600), egui::Rect::from_min_size(egui::pos2(76.0, 150.0), egui::vec2(840.0, 300.0))),
        ((1920, 1080), egui::Rect::from_min_size(egui::pos2(76.0, 160.0), egui::vec2(1800.0, 780.0))),
    ] {
        draw_env(&mut p, &ctx, size, inner, 9.0, &env);
        for r in p.last.rows.iter().chain(&p.last.chart).chain(&p.last.strip).chain(&p.last.table) {
            assert!(inner.expand(1.0).contains_rect(*r), "at {size:?}: {r:?} outside {inner:?}");
        }
        assert!(!p.last.table.is_empty() && p.last.strip.is_some());
    }
    // The problem row: crash and differs need a run.
    p.focus = 1;
    p.horizontal(1, false);
    assert_eq!(p.lines(), 4, "a run row appears");
    p.begin(Start::Find, &ctx, None);
    assert!(p.note.as_deref().is_some_and(|n| n.contains("run")), "{:?}", p.note);
}

#[test]
fn searches_running_at_the_same_time_do_not_share_a_working_folder() {
    // Every search builds its trial stacks in a folder of its own; with one shared folder a second search removes
    // the stack of the first between its folder and its order.txt (seen as "order.txt: No such file or directory").
    let d = ob_testkit::Scratch::new("bench-find-twice");
    let mut pages = Vec::new();
    for k in 0..4 {
        let root = d.path().join(format!("p{k}"));
        std::fs::create_dir_all(&root).unwrap();
        let mods = eight_mods(&root, "m6");
        let (mut p, ctx) = page();
        p.view = View::Find;
        let env = Env { mods_dir: mods, ..Default::default() };
        p.env = env.clone();
        draw_env(&mut p, &ctx, (1280, 800), egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0)), 0.0, &env);
        pages.push((p, ctx, env));
    }
    for (p, ctx, _) in &mut pages {
        p.begin(Start::Find, ctx, None);
        assert!(p.note.is_none(), "{:?}", p.note);
    }
    for (p, ctx, env) in &mut pages {
        match wait(p, ctx, env, |p| p.find.result.clone()) {
            Found::Culprit { mods, .. } => assert_eq!(mods, ["m6"]),
            other => panic!("{other:?}"),
        }
    }
}

#[cfg(unix)]
#[test]
fn a_search_is_cancelled_with_the_row_or_back_and_changes_nothing() {
    let d = ob_testkit::Scratch::new("bench-find-cancel");
    let mods = eight_mods(d.path(), "m2");
    let before = listing(&mods);
    let dir = runs_dir(d.path());
    // A game that takes its time, so the search is still running when it is cancelled.
    let exe = stand_in(d.path(), "#!/bin/sh\nsleep 0.4\nexit 3\n");
    let (mut p, ctx) = page();
    p.view = View::Find;
    let env = Env { runs_dir: Some(dir), mods_dir: mods.clone(), exe, game_root: Some(d.path().to_path_buf()) };
    p.env = env.clone();
    draw_env(&mut p, &ctx, (1280, 800), egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(900.0, 500.0)), 0.0, &env);
    p.find.problem = super::find::Problem::Crash;
    p.begin(Start::Find, &ctx, Some(d.path().join("map.obmap")));
    assert!(p.note.is_none(), "{:?}", p.note);
    assert!(p.find.job.is_some());
    // Esc while it runs stops it (and is taken as that, not as going back).
    assert!(p.back());
    let found = wait(&mut p, &ctx, &env, |p| p.find.result.clone());
    assert_eq!(found, Found::Cancelled);
    assert!(p.find.job.is_none());
    assert_eq!(listing(&mods), before);
}
