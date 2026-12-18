//! The command-line tool's golden tests: each case runs the tool (in this process) on a mod written here and
//! compares its `--json` document with the kept one in `tests/cli/<case>.json` (paths shown as `<tmp>/…`, times
//! as 0), its exit code included. `OB_STUDIO_BLESS=1` rewrites the kept documents; review the diff.
//!
//! Also: every command of the registry is on the command line, every exit code is reached, an edit's flags and
//! the same edit as an operations-file line give the same request, and an edit while Studio holds the mod goes
//! through Studio's inbox.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use glam::{Vec2, Vec3};
use serde_json::Value;

use ob_menus::tools::map::assets::{GivenAssets, TrackInfo};
use ob_assets::world::World;
use ob_formats::formats::roads::{RoadNet, Segment};
use ob_map::tools::map::format::{CustomRace, MapMod, RaceKind, Spot};
use ob_map::tools::map::store;
use ob_studio::browser::media::{GivenMedia, Line, Pcm, Sound};
use ob_studio::browser::views;
use ob_studio::cli::{self, Env};
use ob_studio::history::{self, History, disk};
use ob_studio::registry;
use ob_testkit::Scratch;

#[path = "../../ob-formats/src/formats/route_edit/town.rs"]
mod town;

/// A straight road along +x, 0..400 m, in two segments.
fn straight() -> RoadNet {
    let xs = [0.0, 100.0, 200.0, 200.0, 300.0, 400.0];
    let mut net = RoadNet {
        nodes: xs.iter().enumerate().map(|(i, &x)| (Vec2::new(x, 0.0), i / 3)).collect(),
        links: vec![(0xFF, 0, [-1; 3]); 6],
        along: vec![0.0; 6],
        ..RoadNet::default()
    };
    let seg = |first, exits: [Vec<(usize, u8)>; 2]| Segment {
        first,
        end: first + 3,
        length: 200.0,
        spline_length: 200.0,
        exits,
        barriers: vec![],
        tracks: Default::default(),
    };
    net.segments = vec![seg(0, [vec![], vec![(1, 0)]]), seg(3, [vec![(0, 1)], vec![]])];
    net
}

fn sprint(id: &str, points: &[(f32, f32)]) -> CustomRace {
    let mut r = CustomRace::new(id, 4001, RaceKind::Sprint);
    r.name = "Sprint".into();
    r.checkpoints = points.iter().map(|&(x, y)| Vec2::new(x, y)).collect();
    r.start = Some(Spot { position: Vec3::new(30.0, 0.0, 0.0), heading: 0.0 });
    r.finish = Some(Spot { position: Vec3::new(390.0, 0.0, 0.0), heading: 0.0 });
    r
}

/// A mod folder `docks` with one race on the road (`broken`: a race with one checkpoint beside it).
fn fixture(tag: &str, broken: bool) -> (Scratch, PathBuf) {
    let s = Scratch::new(tag);
    let dir = s.path().join("docks");
    std::fs::create_dir_all(&dir).unwrap();
    let mut races = vec![sprint("sprint", &[(20.0, 0.0), (180.0, 0.0), (380.0, 1.0)])];
    if broken {
        races.push(sprint("short", &[(20.0, 0.0)]));
    }
    let map = MapMod { name: "Docks".into(), author: "Tester".into(), races, ..MapMod::default() };
    std::fs::write(dir.join(store::FILE), map.write()).unwrap();
    (s, dir)
}

fn env() -> Env {
    Env {
        game: Some(PathBuf::from("game")),
        game_source: "NFSU2_ROOT",
        world: Box::new(|_, _| Ok(World::default())),
        media: Box::new(|_| Box::new(GivenMedia::default())),
        records: Box::new(|_, _| Ok(Vec::new())),
        texts: Box::new(|_, _| Ok(Vec::new())),
        assets: Box::new(|_| {
            Box::new(GivenAssets {
                tracks: vec![TrackInfo { number: 4001, name: "Docks".into(), modes: vec!["Circuit".into(), "Sprint".into()], area: "City Core".into() }],
                nets: HashMap::from([(4001, straight())]),
                free_roam: Vec::new(),
                places: Vec::new(),
                routes: HashMap::new(),
                roads: Vec::new(),
            })
        }),
        poll: Duration::from_millis(5),
        author: std::cell::RefCell::new(cli::AUTHOR.to_string()),
        studio: PathBuf::from("no-studio-folder"),
    }
}

fn no_game() -> Env {
    Env { game: None, world: Box::new(|_, _| Err("no game".into())), ..env() }
}

fn argv(words: &[&str], dir: &Path) -> Vec<String> {
    words.iter().map(|w| w.replace("<mod>", &dir.to_string_lossy())).collect()
}

/// Every in-process call of the tool works on a cache folder of its own under the temp folder: `modpack report` and
/// friends unpack packs into the asset cache, which without the harness feature would be the player's. Asserted on
/// each call, so a change that brings the real folder back fails here instead of writing there.
fn private_cache() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let d = std::env::temp_dir().join(format!("ob-studio-cli-cache-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::mem::forget(ob_core::cache::override_dir(d));
    });
    let dir = ob_core::cache::dir().expect("the cache is on");
    assert!(dir.starts_with(std::env::temp_dir()), "the tool's cache is not the player's: {}", dir.display());
}

/// The tool's run: (exit code, stdout, stderr).
fn run(words: &[&str], dir: &Path, env: &Env) -> (i32, String, String) {
    private_cache();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = cli::run(&argv(words, dir), env, &mut out, &mut err);
    (code, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
}

/// Paths under the scratch folder as `<tmp>/…` (with `/` on every system), times as 0, the build line and a pack's size
/// (which holds the build line) as placeholders.
fn normal(v: &mut Value, tmp: &str) {
    match v {
        Value::String(s) => {
            let t = s.replace(tmp, "<tmp>");
            if t != *s {
                *s = t.replace('\\', "/");
            }
            // The holder's process id.
            if let Some(i) = s.find("(process ") {
                let end = s[i..].find(')').map_or(s.len(), |e| i + e);
                s.replace_range(i..end, "(process <pid>");
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|x| normal(x, tmp)),
        Value::Object(o) => {
            // A written pack's size depends on the build line inside it, so it is checked against the file on disk
            // (the document must tell the truth) and kept out of the golden.
            if let (Some(to), Some(n)) = (o.get("to").and_then(Value::as_str), o.get("bytes").and_then(Value::as_u64)) {
                if to.ends_with(".obpk") {
                    let len = std::fs::metadata(to).unwrap_or_else(|e| panic!("{to}: {e}")).len();
                    assert_eq!(n, len, "{to}: \"bytes\" is the written file's size");
                    o.insert("bytes".into(), Value::from("<bytes>"));
                }
            }
            for (k, x) in o.iter_mut() {
                if k == "time_ms" {
                    *x = Value::from(0);
                } else if k == "build" {
                    // The build line differs with every build.
                    *x = Value::from("<build>");
                } else {
                    normal(x, tmp);
                }
            }
        }
        _ => {}
    }
}

/// Run `words --json` and compare its document with the kept `tests/cli/<case>.json`; the exit code.
fn golden(case: &str, words: &[&str], s: &Scratch, dir: &Path, env: &Env) -> i32 {
    let mut w = words.to_vec();
    w.push("--json");
    let (code, out, err) = run(&w, dir, env);
    assert!(err.is_empty(), "{case}: --json writes nothing to stderr: {err}");
    let mut doc: Value =
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("{case}: not one JSON document ({e}): {out}"));
    assert_eq!(doc["exit"], code, "{case}: the document's exit code");
    assert_eq!(doc["format"], 1, "{case}");
    normal(&mut doc, &s.path().to_string_lossy());
    let now = serde_json::to_string_pretty(&doc).unwrap() + "\n";
    let path = format!("{}/tests/cli/{case}.json", env!("CARGO_MANIFEST_DIR"));
    if std::env::var_os("OB_STUDIO_BLESS").is_some() {
        std::fs::create_dir_all(Path::new(&path).parent().unwrap()).unwrap();
        std::fs::write(&path, &now).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
    assert!(kept == now, "{case}: differs from tests/cli/{case}.json (OB_STUDIO_BLESS=1 rewrites it):\n{now}");
    code
}

fn text_of(dir: &Path) -> String {
    text(dir)
}

fn text(dir: &Path) -> String {
    std::fs::read_to_string(dir.join(store::FILE)).unwrap()
}

#[test]
fn help_and_usage_errors() {
    let (s, dir) = fixture("cli-usage", false);
    let e = env();
    let cases: &[(&str, &[&str], i32)] = &[
        ("help", &["help"], cli::OK),
        ("help-race-point-add", &["help", "race", "point", "add"], cli::OK),
        ("unknown-command", &["frobnicate", "--mod", "<mod>"], cli::USAGE),
        ("unknown-flag", &["race", "delete", "--mod", "<mod>", "--race", "sprint", "--colour", "red"], cli::USAGE),
        ("missing-argument", &["race", "delete", "--mod", "<mod>"], cli::USAGE),
        ("bad-value", &["race", "set", "--mod", "<mod>", "--race", "sprint", "--laps", "many"], cli::USAGE),
        ("bad-enum", &["race", "set", "--mod", "<mod>", "--race", "sprint", "--kind", "rally"], cli::USAGE),
        ("no-mod-flag", &["race", "delete", "--race", "sprint"], cli::USAGE),
        ("no-command", &[], cli::USAGE),
        ("dry-run-of-a-read", &["checks", "run", "--mod", "<mod>", "--dry-run"], cli::USAGE),
        ("not-a-mod", &["race", "delete", "--mod", "<mod>/nothing", "--race", "sprint"], cli::FAILED),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    // Nothing above changed the mod or made its editor folder.
    assert!(!dir.join(store::EDITOR_DIR).exists());
}

#[test]
fn every_registered_command_is_on_the_command_line() {
    let (s, dir) = fixture("cli-commands", false);
    for c in registry::COMMANDS {
        let mut words: Vec<&str> = vec!["help"];
        words.extend(c.name.split('.'));
        let (code, out, _) = run(&[&words[..], &["--json"]].concat(), &dir, &env());
        assert_eq!(code, cli::OK, "{}", c.name);
        let doc: Value = serde_json::from_str(&out).unwrap();
        let flags: Vec<&str> =
            doc["commands"][0]["flags"].as_array().unwrap().iter().map(|f| f["flag"].as_str().unwrap()).collect();
        let want: Vec<String> = c.args.iter().map(|a| format!("--{}", a.key)).collect();
        assert_eq!(flags, want, "{}", c.name);
    }
    drop(s);
}

#[test]
fn every_exit_code_is_documented() {
    let doc =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/modding/studio-cli.md")).unwrap();
    for (code, kind, _) in cli::EXIT_CODES {
        assert!(doc.contains(&format!("| {code} | `{kind}` |")), "docs/modding/studio-cli.md lacks exit code {code}");
    }
    for c in registry::COMMANDS {
        assert!(
            doc.contains(&format!("`{}`", c.name.replace('.', " "))),
            "docs/modding/studio-cli.md lacks `{}`",
            c.name
        );
    }
}

#[test]
fn edits_dry_run_make_steps_and_refuse() {
    let (s, dir) = fixture("cli-edits", false);
    let e = env();
    let before = text(&dir);
    let set = ["race", "set", "--mod", "<mod>", "--race", "sprint", "--name", "Docks run", "--laps", "1"];
    assert_eq!(golden("race-set-dry-run", &[&set[..], &["--dry-run"]].concat(), &s, &dir, &e), cli::OK);
    assert_eq!(text(&dir), before, "a dry run writes nothing");
    assert!(!dir.join(store::EDITOR_DIR).exists(), "a dry run makes no editor folder");

    assert_eq!(golden("race-set", &set, &s, &dir, &e), cli::OK);
    assert!(text(&dir).contains("name = Docks run"));
    assert_eq!(golden("race-set-unchanged", &set, &s, &dir, &e), cli::OK);
    assert_eq!(
        golden(
            "race-create",
            &["race", "create", "--mod", "<mod>", "--track", "4001", "--id", "second", "--kind", "circuit"],
            &s,
            &dir,
            &e
        ),
        cli::OK
    );
    assert_eq!(
        golden(
            "race-point-add",
            &[
                "race",
                "point",
                "add",
                "--mod",
                "<mod>",
                "--race",
                "second",
                "--part",
                "checkpoint",
                "--position",
                "50,0,0"
            ],
            &s,
            &dir,
            &e
        ),
        cli::OK
    );
    assert_eq!(
        golden(
            "race-point-move-later",
            &[
                "race",
                "point",
                "move",
                "--mod",
                "<mod>",
                "--race",
                "sprint",
                "--part",
                "checkpoint",
                "--index",
                "0",
                "--later"
            ],
            &s,
            &dir,
            &e
        ),
        cli::OK
    );
    assert_eq!(
        golden("race-delete-refused", &["race", "delete", "--mod", "<mod>", "--race", "nope"], &s, &dir, &e),
        cli::FAILED
    );
    assert_eq!(
        golden(
            "pack-details",
            &["pack", "details", "--mod", "<mod>", "--description", "Night at the docks"],
            &s,
            &dir,
            &e
        ),
        cli::OK
    );
    // A prop edit reads the world: refused on an empty one, exit 4 without the game.
    assert_eq!(
        golden("props-delete-refused", &["props", "delete", "--mod", "<mod>", "--key", "added:a9"], &s, &dir, &e),
        cli::FAILED
    );
    assert_eq!(
        golden(
            "props-delete-no-game",
            &["props", "delete", "--mod", "<mod>", "--key", "added:a9"],
            &s,
            &dir,
            &no_game()
        ),
        cli::NO_GAME
    );
    // The look edits read the world too: the swap, the tint and the revert are refused the same way.
    for (case, words) in [
        ("props-swap-refused", vec!["props", "swap", "--key", "added:a9", "--from", "WALL_A", "--to", "WALL_B"]),
        ("props-tint-refused", vec!["props", "tint", "--key", "added:a9", "--tint", "1,0.5,0.25"]),
        ("props-look-reset-refused", vec!["props", "look", "reset", "--key", "added:a9"]),
    ] {
        let mut a = words.clone();
        a.splice(2..2, ["--mod", "<mod>"]);
        if words[1] == "look" {
            a = vec!["props", "look", "reset", "--mod", "<mod>", "--key", "added:a9"];
        }
        assert_eq!(golden(case, &a, &s, &dir, &e), cli::FAILED, "{case}");
    }
    assert_eq!(golden("history-show", &["history", "show", "--mod", "<mod>"], &s, &dir, &e), cli::OK);
    // The steps are the tool's, in the mod's history, and undo takes them back in Studio.
    let mut h =
        History::open(&dir, &dir.join(store::EDITOR_DIR), &[store::FILE], "test", std::sync::Arc::new(disk::Real))
            .unwrap();
    assert_eq!(h.steps().len(), 5);
    assert!(h.steps().iter().all(|s| s.author == cli::AUTHOR));
    assert_eq!(h.undo("test").unwrap().as_deref(), Some("Mod details"));
}

#[test]
fn a_list_flag_takes_numbers_separated_by_commas_or_json() {
    // `lamps put --colour 255,190,110` as docs/modding/map-editor.md shows it (a list of u8 read as text was refused).
    let (_s, dir) = fixture("cli-list-flags", false);
    let e = env();
    let put = ["lamps", "put", "--mod", "<mod>", "--id", "corner", "--position", "120,-40,6", "--colour", "255,190,110"];
    let (code, out, err) = run(&put, &dir, &e);
    assert_eq!(code, cli::OK, "{out}{err}");
    assert!(text(&dir).contains("colour = 255 190 110"), "{}", text(&dir));
    let (code, out, err) = run(&["lamps", "put", "--mod", "<mod>", "--id", "corner", "--colour", "[120, 160, 255]"], &dir, &e);
    assert_eq!(code, cli::OK, "{out}{err}");
    assert!(text(&dir).contains("colour = 120 160 255"), "{}", text(&dir));
    let (code, _, err) = run(&["lamps", "put", "--mod", "<mod>", "--id", "corner", "--colour", "red"], &dir, &e);
    assert_ne!(code, cli::OK);
    assert!(err.contains("--colour: expected whole numbers separated by commas"), "{err}");
    let (code, _, err) = run(&["collision", "ground", "--mod", "<mod>", "--outline", "1,2,3", "--surface", "16"], &dir, &e);
    assert_ne!(code, cli::OK);
    assert!(err.contains("--outline: expected a JSON list"), "{err}");
}

#[test]
fn an_operations_file_is_one_step_and_its_lines_are_the_flags_requests() {
    let (s, dir) = fixture("cli-ops", false);
    let e = env();
    // The request a command's flags make, as the tool prints it …
    let (_, out, _) =
        run(&["race", "set", "--mod", "<mod>", "--race", "sprint", "--laps", "1", "--dry-run", "--json"], &dir, &e);
    let line = serde_json::to_string(&serde_json::from_str::<Value>(&out).unwrap()["request"]).unwrap();
    // … is an operations file's line.
    let ops = s.path().join("ops.jsonl");
    std::fs::write(
        &ops,
        format!("# two edits\n{line}\n{{\"op\":\"rename_race\",\"race\":\"sprint\",\"name\":\"Docks run\"}}\n"),
    )
    .unwrap();
    let file = ops.to_string_lossy().to_string();
    let apply = ["ops", "apply", "--mod", "<mod>", "--file", &file, "--label", "Shorter sprint"];
    assert_eq!(golden("ops-apply-dry-run", &[&apply[..], &["--dry-run"]].concat(), &s, &dir, &e), cli::OK);
    assert_eq!(golden("ops-apply", &apply, &s, &dir, &e), cli::OK);
    let h = History::open_read(&dir, &dir.join(store::EDITOR_DIR), &[store::FILE], std::sync::Arc::new(disk::Real))
        .unwrap();
    assert_eq!(h.steps().len(), 1, "one step for the whole file");
    assert_eq!(h.steps()[0].label, "Shorter sprint");

    std::fs::write(&ops, "{\"op\":\"rename_race\",\"race\":\"sprint\",\"name\":\"x\"}\n{\"op\":\"frob\"}\n").unwrap();
    assert_eq!(
        golden("ops-apply-bad-line", &["ops", "apply", "--mod", "<mod>", "--file", &file], &s, &dir, &e),
        cli::USAGE
    );
}

#[test]
fn the_checks_run_and_exit_3_on_an_error() {
    let (s, dir) = fixture("cli-checks", false);
    assert_eq!(golden("checks-ok", &["checks", "run", "--mod", "<mod>"], &s, &dir, &env()), cli::OK);
    assert_eq!(golden("hud-export-no-game", &["hud", "export"], &s, &dir, &no_game()), cli::NO_GAME);
    assert_eq!(golden("anim-list-no-game", &["anim", "list"], &s, &dir, &no_game()), cli::NO_GAME);
    assert_eq!(golden("anim-check-none", &["anim", "check", "--mod", "<mod>"], &s, &dir, &env()), cli::OK);
    assert_eq!(golden("checks-no-game", &["checks", "run", "--mod", "<mod>"], &s, &dir, &no_game()), cli::NO_GAME);
    // An empty --game is not a game folder: the lookup goes on (NFSU2_ROOT, the launcher's folder) and says how.
    let (code, _, err) = run(&["checks", "run", "--mod", "<mod>", "--game", ""], &dir, &no_game());
    assert_eq!(code, cli::NO_GAME, "{err}");
    assert!(err.contains("set NFSU2_ROOT"), "{err}");
    let (s, dir) = fixture("cli-checks-broken", true);
    assert_eq!(golden("checks-errors", &["checks", "run", "--mod", "<mod>"], &s, &dir, &env()), cli::CHECKS);
    let (code, out, _) = run(&["checks", "run", "--mod", "<mod>"], &dir, &env());
    assert_eq!(code, cli::CHECKS);
    assert!(out.lines().last().unwrap().starts_with("1 error(s)"), "{out}");
}

#[test]
fn while_studio_has_the_mod_the_edit_goes_through_its_inbox() {
    let (s, dir) = fixture("cli-inbox", false);
    let edir = dir.join(store::EDITOR_DIR);
    let mut studio =
        History::open(&dir, &edir, &[store::FILE], history::STUDIO, std::sync::Arc::new(disk::Real)).unwrap();
    assert!(studio.writable());
    let e = env();
    let set = ["race", "set", "--mod", "<mod>", "--race", "sprint", "--name", "Other"];
    assert_eq!(golden("inbox-busy", &[&set[..], &["--no-inbox"]].concat(), &s, &dir, &e), cli::BUSY);
    assert_eq!(golden("inbox-timed-out", &[&set[..], &["--wait", "0.05"]].concat(), &s, &dir, &e), cli::TIMED_OUT);
    // The request stays: Studio makes it at its next look.
    let t = studio.tick(Instant::now()).unwrap();
    assert_eq!(t.answered.len(), 1);
    assert_eq!(studio.steps().len(), 1);

    // Studio looking at its inbox while the tool waits.
    let words = argv(&["race", "set", "--mod", "<mod>", "--race", "sprint", "--name", "Docks run", "--json"], &dir);
    let tool = std::thread::spawn(move || {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = cli::run(&words, &env(), &mut out, &mut err);
        (code, String::from_utf8(out).unwrap())
    });
    while !tool.is_finished() {
        studio.tick(Instant::now()).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
    let (code, out) = tool.join().unwrap();
    assert_eq!(code, cli::OK, "{out}");
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((doc["via"].as_str(), doc["step"].as_u64()), (Some("inbox"), Some(2)));
    assert_eq!(studio.steps().len(), 2);
    assert!(studio.steps()[1].label.ends_with("Rename race"), "{}", studio.steps()[1].label);
    assert!(studio.doc(store::FILE).unwrap().contains("name = Docks run"));
}

/// The game for Looks: a world with one texture, `ROAD` (4×4 grey).
fn looks_env() -> Env {
    use ob_formats::formats::texture::{Blend, PixelFormat, Scroll, Texture};
    Env {
        world: Box::new(|_, _| {
            let mut w = World::default();
            let t = Texture {
                name: "ROAD".into(),
                hash: 0x0000_0ABC,
                width: 4,
                height: 4,
                format: PixelFormat::Rgba8,
                mip_count: 1,
                data: [90u8, 90, 90, 255].repeat(16).into(),
                palette: vec![],
                alpha_test: false,
                blend: Blend::None,
                rendering_order: 0,
                late_buckets: false,
                scroll: Scroll::default(),
            };
            w.textures.insert(t.hash, t);
            Ok(w)
        }),
        ..env()
    }
}

#[test]
fn looks_open_import_and_list() {
    let (s, dir) = fixture("cli-looks", false);
    let e = looks_env();
    let open = ["looks", "open", "--mod", "<mod>", "--texture", "world:0xABC"];
    assert_eq!(golden("looks-open", &open, &s, &dir, &e), cli::OK);
    let work = dir.join("work/looks/world/ROAD.png");
    assert!(work.is_file());
    assert_eq!(golden("looks-blank-over-paint", &[&open[..], &["--blank"]].concat(), &s, &dir, &e), cli::FAILED);
    assert_eq!(
        golden("looks-bad-texture", &["looks", "open", "--mod", "<mod>", "--texture", "ui:1"], &s, &dir, &e),
        cli::USAGE
    );
    // The paint program saves; `looks import` takes it in as one step.
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([250, 10, 10, 255]));
    img.save(&work).unwrap();
    let import = ["looks", "import", "--mod", "<mod>", "--texture", "world:0x00000ABC"];
    assert_eq!(golden("looks-import", &import, &s, &dir, &e), cli::OK);
    assert!(dir.join("textures/world/00000ABC.png").is_file(), "the pack data");
    assert_eq!(golden("looks-list", &["looks", "list", "--mod", "<mod>"], &s, &dir, &e), cli::OK);
    // `pack export`: the texture started from the game's pixels, so the export needs the yes.
    let zip = s.path().join("shared/docks.zip");
    let to = zip.to_string_lossy().to_string();
    assert_eq!(
        golden("pack-export-derived", &["pack", "export", "--mod", "<mod>", "--to", &to], &s, &dir, &e),
        cli::FAILED
    );
    assert!(!zip.exists());
    let (code, out, _) = run(&["pack", "export", "--mod", "<mod>", "--to", &to, "--derived-ok", "--json"], &dir, &e);
    assert_eq!(code, cli::OK, "{out}");
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["derived"], 1);
    assert_eq!(doc["build"], ob_studio::share::build());
    let fresh = s.path().join("fresh-maps");
    let f = ob_map::tools::map::share::import(&fresh, &zip).unwrap();
    assert!(fresh.join(&f).join("textures/world/00000ABC.png").is_file());
    assert!(!fresh.join(&f).join("work").exists());
    // `modpack export`: the same yes for the same texture; the pack holds the race and the texture as their own files.
    let packs = s.path().join("packs");
    let pto = packs.to_string_lossy().to_string();
    assert_eq!(
        golden("modpack-export-derived", &["modpack", "export", "--mod", "<mod>", "--to", &pto], &s, &dir, &e),
        cli::FAILED
    );
    assert!(!packs.exists());
    let (code, out, _) = run(
        &["modpack", "export", "--mod", "<mod>", "--to", &pto, "--derived-ok", "--version", "1.2.0", "--json"],
        &dir,
        &e,
    );
    assert_eq!(code, cli::OK, "{out}");
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["id"], "docks");
    let file = packs.join("docks-1.2.0.obpk");
    assert_eq!(doc["to"], file.to_string_lossy().as_ref());
    let b = ob_asset_format::bundle::Bundle::open(&file, ob_asset_format::bundle::Kind::PackFile).unwrap();
    b.verify().unwrap();
    for f in ["pack.toml", "provenance.toml", "races/sprint.toml", "world/_any/textures/images/0x00000ABC.png"] {
        assert!(b.get(f).is_some(), "{f}");
    }
    assert!(b.get("map.obmap").is_none());
    assert_eq!(
        run(&["modpack", "export", "--mod", "<mod>", "--to", &pto, "--derived-ok", "--version", "one"], &dir, &e).0,
        cli::USAGE
    );
    // `modpack report`: the pack file read in words, nothing written; a name that is no pack is refused.
    let (code, out, _) = run(&["modpack", "report", "--pack", &file.to_string_lossy(), "--json"], &dir, &e);
    assert_eq!(code, cli::OK, "{out}");
    let doc: Value = serde_json::from_str(&out).unwrap();
    let rep = doc["report"].as_str().unwrap();
    assert!(rep.starts_with("Edit report: ") && rep.contains("Compared with the game") && rep.contains("Races"), "{rep}");
    let rto = s.path().join("report.txt");
    let (code, _, _) = run(&["modpack", "report", "--pack", &file.to_string_lossy(), "--to", &rto.to_string_lossy()], &dir, &e);
    assert_eq!((code, std::fs::read_to_string(&rto).unwrap()), (cli::OK, rep.to_string()));
    assert_eq!(run(&["modpack", "report", "--pack", "no-such-pack"], &dir, &e).0, cli::FAILED);
    // `modpack convert`: the plain mod (its zip from `pack export`) becomes a pack, refused when it is neither kind.
    let conv = s.path().join("converted");
    let (cto, czip) = (conv.to_string_lossy().to_string(), zip.to_string_lossy().to_string());
    let words = ["modpack", "convert", "--from", &czip, "--to", &cto, "--id", "docks-old", "--derived-ok"];
    assert_eq!(golden("modpack-convert", &words, &s, &dir, &e), cli::OK);
    let b = ob_asset_format::bundle::Bundle::open(
        &conv.join("docks-old-1.0.0.obpk"),
        ob_asset_format::bundle::Kind::PackFile,
    )
    .unwrap();
    let prov = String::from_utf8(b.read(b.get("provenance.toml").unwrap()).unwrap().into_owned()).unwrap();
    assert!(prov.contains("converted = true"), "{prov}");
    let nothing = s.path().join("nothing");
    std::fs::create_dir_all(&nothing).unwrap();
    let nothing = nothing.to_string_lossy().to_string();
    let (code, _, err) = run(&["modpack", "convert", "--from", &nothing, "--to", &cto], &dir, &e);
    assert_eq!(code, cli::FAILED);
    assert!(err.contains("neither a map mod"), "{err}");
    let h =
        History::open_read(&dir, &dir.join(store::EDITOR_DIR), ob_studio::MOD_DOCS, std::sync::Arc::new(disk::Real))
            .unwrap();
    assert_eq!(h.steps().last().map(|s| s.label.as_str()), Some("Paint ROAD"));
    // `looks watch` for a moment: nothing new saved, nothing made.
    let (code, out, _) = run(&["looks", "watch", "--mod", "<mod>", "--seconds", "0.2", "--json"], &dir, &e);
    assert_eq!(code, cli::OK);
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["saves"], serde_json::json!([]));
}

/// Every edit the tool reports made leaves a mod that reads: a value the file format refuses (more than one lap
/// for a sprint, a rotation that is not one) is refused before anything is written, the dry run says the same,
/// and the mod still opens afterwards. Each case once wrote a `map.obmap` that no command could read again.
#[test]
fn an_edit_never_leaves_a_mod_that_does_not_read() {
    let s = Scratch::new("cli-unreadable");
    let dir = s.path().join("m");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(store::FILE), "overbright-map 1\nname = L\n").unwrap();
    let e = env();
    let ok = |words: &[&str]| {
        let (code, out, err) = run(words, &dir, &e);
        assert_eq!(code, cli::OK, "{words:?}: {out}{err}");
    };
    ok(&["race", "create", "--mod", "<mod>", "--track", "4001", "--id", "s1"]);
    let ops = s.path().join("ops.jsonl");
    std::fs::write(
        &ops,
        "{\"op\":\"set_kind\",\"race\":\"s1\",\"kind\":\"sprint\"}\n{\"op\":\"set_laps\",\"race\":\"s1\",\"laps\":5}\n",
    )
    .unwrap();
    let file = ops.to_string_lossy().to_string();
    let to = r#"{"id":"s1","name":"s1","track":4001,"backward":false,"kind":"sprint","laps":7,"checkpoints":[],"grid":[],"start":null,"finish":null}"#;
    let zero = "0,0,0,0,0,0,0,0,0";
    let bad: [&[&str]; 6] = [
        &["race", "set", "--mod", "<mod>", "--race", "s1", "--laps", "3"],
        &["race", "set", "--mod", "<mod>", "--race", "s1", "--laps", "3", "--kind", "sprint"],
        &["race", "put", "--mod", "<mod>", "--race", "s1", "--to", to],
        &["ops", "apply", "--mod", "<mod>", "--file", &file],
        &["props", "move", "--mod", "<mod>", "--key", "added:a1", "--position", "1,1,1", "--rotation", zero],
        &["props", "add", "--mod", "<mod>", "--solid", "BOX", "--position", "1,2,3", "--rotation", zero],
    ];
    let before = text(&dir);
    for words in bad {
        for dry in [true, false] {
            let mut w = words.to_vec();
            if dry {
                w.push("--dry-run");
            }
            w.push("--json");
            let (code, out, _) = run(&w, &dir, &e);
            let doc: Value = serde_json::from_str(&out).unwrap();
            assert_eq!(code, cli::FAILED, "{w:?} is refused: {out}");
            assert_eq!(doc["error"]["reason"], "bad_value", "{w:?}: {out}");
            let detail = doc["error"]["detail"].as_str().unwrap_or_default();
            assert!(detail.contains("one lap") || detail.contains("unit axes"), "{w:?} says why: {out}");
            assert_eq!(text(&dir), before, "{w:?} wrote nothing");
            let (code, out, err) = run(&["history", "show", "--mod", "<mod>"], &dir, &e);
            assert_eq!(code, cli::OK, "the mod still reads after {w:?}: {out}{err}");
        }
    }
    // The same race as a circuit takes its laps.
    ok(&["race", "set", "--mod", "<mod>", "--race", "s1", "--kind", "circuit", "--laps", "3"]);
    assert!(MapMod::parse(&text(&dir)).unwrap().races[0].laps == 3);
}

/// A mod an older tool left unreadable (a sprint with 3 laps) says why on every command and how to repair it;
/// `pack repair` makes the one safe repair as one step and the mod reads again. A file with no safe repair is
/// refused as it is.
#[test]
fn a_mod_left_unreadable_says_so_and_pack_repair_mends_it() {
    let s = Scratch::new("cli-repair");
    let dir = s.path().join("b");
    std::fs::create_dir_all(&dir).unwrap();
    let broken = "overbright-map 1\nname = B\n\n[race]\nid = s1\ntrack = 4001\nmode = sprint\nlaps = 3\n";
    std::fs::write(dir.join(store::FILE), broken).unwrap();
    let e = env();
    let (code, out, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    assert_eq!(code, cli::FAILED);
    let doc: Value = serde_json::from_str(&out).unwrap();
    let msg = doc["error"]["message"].as_str().unwrap();
    assert!(msg.contains("line 8: a sprint race runs one lap") && msg.contains("pack repair"), "{msg}");
    assert_eq!(doc["error"]["repair"]["fixes"].as_array().unwrap().len(), 1, "{out}");
    // The known writer bug is named; with no record of who wrote the file it was an older build.
    assert!(msg.contains("An older build wrote a sprint or drift race with more than one lap"), "{msg}");
    assert_eq!(doc["error"]["repair"]["writer_bugs"][0]["id"], "laps-on-a-sprint", "{out}");
    assert!(doc["error"]["repair"]["writer_bugs"][0]["written_by"].is_null());
    let (code, _, _) = run(&["pack", "repair", "--mod", "<mod>", "--dry-run"], &dir, &e);
    assert_eq!((code, text(&dir).as_str()), (cli::OK, broken), "a dry run writes nothing");
    let (code, out, err) = run(&["pack", "repair", "--mod", "<mod>"], &dir, &e);
    assert_eq!(code, cli::OK, "{out}{err}");
    let m = MapMod::parse(&text(&dir)).expect("reads again");
    assert_eq!((m.races[0].kind, m.races[0].laps), (RaceKind::Sprint, 1));
    let (code, out, _) = run(&["pack", "repair", "--mod", "<mod>"], &dir, &e);
    assert!(code == cli::OK && out.contains("Nothing to repair"), "{out}");
    // A file the mod's record says a named build wrote: the finding names that build.
    std::fs::write(dir.join(store::FILE), broken).unwrap();
    std::fs::remove_dir_all(dir.join(store::EDITOR_DIR)).unwrap();
    std::fs::create_dir_all(dir.join(store::EDITOR_DIR)).unwrap();
    std::fs::write(
        dir.join(store::EDITOR_DIR).join(ob_studio::history::SAVED_BY),
        r#"{"build":"Overbright 0.5.0 (build 00000000000000aa)","at":1,"docs":{}}"#,
    )
    .unwrap();
    let (_, out, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    let msg = doc["error"]["message"].as_str().unwrap();
    assert!(msg.contains("Overbright 0.5.0 (build 00000000000000aa) wrote a sprint or drift race"), "{msg}");
    assert_eq!(doc["error"]["repair"]["writer_bugs"][0]["written_by"], "Overbright 0.5.0 (build 00000000000000aa)");
    // No safe repair: refused, the file kept.
    let zero =
        "overbright-map 1\n\n[prop.add]\nregion = L4RA\nsolid = X\nposition = 0 0 0\nrotation = 0 0 0 0 0 0 0 0 0\n";
    std::fs::write(dir.join(store::FILE), zero).unwrap();
    let (code, _, err) = run(&["pack", "repair", "--mod", "<mod>"], &dir, &e);
    assert!(code == cli::FAILED && err.contains("no safe repair"), "{err}");
    assert_eq!(text(&dir), zero);
}

#[test]
fn pack_create_makes_a_new_mod_and_refuses_clashes_and_bad_names() {
    let (s, _) = fixture("cli-create", false);
    let maps = s.path().to_path_buf();
    let e = no_game();
    let cases: &[(&str, &[&str], i32)] = &[
        ("pack-create", &["pack", "create", "--name", "Harbour edits", "--maps", "<mod>"], cli::OK),
        (
            "pack-create-folder",
            &["pack", "create", "--name", "Night lights", "--folder", "night_2", "--maps", "<mod>"],
            cli::OK,
        ),
        ("pack-create-folder-used", &["pack", "create", "--name", "Harbour edits", "--maps", "<mod>"], cli::FAILED),
        (
            "pack-create-name-used",
            &["pack", "create", "--name", "docks", "--folder", "d2", "--maps", "<mod>"],
            cli::FAILED,
        ),
        ("pack-create-no-name", &["pack", "create", "--name", "  ", "--maps", "<mod>"], cli::USAGE),
        (
            "pack-create-bad-folder",
            &["pack", "create", "--name", "X", "--folder", "../up", "--maps", "<mod>"],
            cli::USAGE,
        ),
        ("pack-create-missing-name", &["pack", "create", "--maps", "<mod>"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &maps, &e), *code, "{case}");
    }
    assert_eq!(store::list(&maps), ["docks", "harbour-edits", "night_2"]);
    let made = store::read_file(&maps.join("harbour-edits").join(store::FILE)).unwrap();
    assert_eq!(made.name, "Harbour edits");
    assert!(made.props.is_empty() && made.races.is_empty());
    // The new mod is one the other commands take.
    let (code, out, _) = run(&["history", "show", "--mod", "<mod>/harbour-edits"], &maps, &e);
    assert_eq!(code, cli::OK, "{out}");
    // The plain text says where it is and how to edit it.
    let (code, out, _) = run(&["pack", "create", "--name", "Third", "--maps", "<mod>"], &maps, &e);
    assert_eq!(code, cli::OK);
    assert!(out.contains("Made Third in ") && out.contains("--mod "), "{out}");
}

/// A start written at a height with no road (z = 0 under the road, or none given) takes the road's height when
/// the game's world is at hand; a point with no floor under it at all is an error of the checks.
#[test]
fn race_points_take_the_road_height_and_the_checks_look_under_them() {
    let (_s, dir) = fixture("cli-floor", false);
    // A flat floor at z = 0 for 200 m around the origin; the sprint's finish (x = 390) is off it.
    let flat = Env { world: Box::new(|_, _| Ok(World::flat(200.0))), ..env() };
    let point = |verb: &str, part: &str, at: &str| {
        let w = ["race", "point", verb, "--mod", "<mod>", "--race", "sprint", "--part", part, "--position", at];
        run(&w, &dir, &flat)
    };
    let (code, _, err) = point("add", "start", "30,0,-30");
    assert_eq!(code, cli::OK, "{err}");
    let map = store::read_file(&dir.join(store::FILE)).unwrap();
    assert_eq!(map.races[0].start.unwrap().position, Vec3::new(30.0, 0.0, 0.0), "on the road, not 30 m under it");
    // The default grid's first slot moved past the floor's edge.
    let (code, _, err) = point("move", "grid", "300,0,-4");
    assert_eq!(code, cli::OK, "{err}");
    let map = store::read_file(&dir.join(store::FILE)).unwrap();
    assert_eq!(map.races[0].grid[0].position, Vec3::new(300.0, 0.0, -4.0), "no road there: kept as given");
    let (code, out, _) = run(&["checks", "run", "--mod", "<mod>"], &dir, &flat);
    assert_eq!(code, cli::CHECKS, "{out}");
    assert!(out.contains("grid slot 1 has no floor under it") && out.contains("fall through the world"), "{out}");
    assert!(out.contains("the finish line has no floor under it"), "{out}");
    assert!(!out.contains("start line has no floor"), "{out}");
}

/// The placement and collision checks on a hand-built mod: a wall across the race's road, two rails with a gap, a
/// sliver of a wall. `checks run` lists them with their codes, runs to the end and leaves the mod's file as it was.
#[test]
fn checks_run_lists_the_placement_findings_and_changes_nothing() {
    let (_s, dir) = fixture("cli-placement", false);
    let wall = |id: &str, from: [f32; 3], to: [f32; 3], height: f32| ob_map::tools::map::format::CollisionEdit::Wall {
        id: id.into(),
        region: "L4RA".into(),
        from: from.into(),
        to: to.into(),
        height,
        surface: 0,
    };
    let mut map = store::read_file(&dir.join(store::FILE)).unwrap();
    map.collision = vec![
        wall("across", [200.0, -8.0, 0.0], [200.0, 8.0, 0.0], 3.0),
        wall("rail-a", [100.0, 30.0, 0.0], [110.0, 30.0, 0.0], 2.0),
        wall("rail-b", [111.0, 30.0, 0.0], [120.0, 30.0, 0.0], 2.0),
        wall("sliver", [150.0, 60.0, 0.0], [160.0, 60.0, 0.0], 0.5),
    ];
    std::fs::write(dir.join(store::FILE), map.write()).unwrap();
    let before = std::fs::read(dir.join(store::FILE)).unwrap();
    let flat = Env { world: Box::new(|_, _| Ok(World::flat(600.0))), ..env() };
    let (code, out, err) = run(&["checks", "run", "--mod", "<mod>", "--json"], &dir, &flat);
    assert_eq!(code, cli::CHECKS, "{out}{err}");
    let doc: Value = serde_json::from_str(&out).unwrap();
    let codes: Vec<&str> = doc["checks"].as_array().unwrap().iter().filter_map(|c| c["code"].as_str()).collect();
    for want in ["wall_across_road", "wall_gap"] {
        assert!(codes.contains(&want), "{want} in {codes:?}");
    }
    let across = doc["checks"].as_array().unwrap().iter().find(|c| c["code"] == "wall_across_road").unwrap();
    assert_eq!((across["level"].as_str(), across["wall"].as_str()), (Some("error"), Some("across")));
    assert_eq!(doc["placement"]["complete"], true);
    assert_eq!(doc["placement"]["total"], 4);
    assert_eq!(std::fs::read(dir.join(store::FILE)).unwrap(), before, "the checks never change the mod");
    // Without the game the placement checks do not run, and the document says so.
    let (_, out, _) = run(&["checks", "run", "--mod", "<mod>", "--json"], &dir, &no_game());
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert!(doc.get("placement").is_none_or(|p| p["ran"] == false), "{doc}");
}

/// The game for the list commands: a region with cones, a barrier and a sign placed, one texture named ROAD.
fn lists_env() -> Env {
    use ob_formats::formats::solid::Solid;
    let solid = |name: &str| Solid {
        name: name.into(),
        hash: 0,
        bbox_min: [-0.5, -0.5, 0.0],
        bbox_max: [0.5, 0.5, 1.0],
        textures: vec![0x0000_0ABC],
        vertices: Vec::new(),
        normals: Vec::new(),
        light_materials: Vec::new(),
        indices: vec![0; 6],
        materials: vec![ob_formats::formats::solid::Material {
            texture_slot: 0,
            light_material: 0xFF,
            first_index: 0,
            index_count: 3,
            flags: 0,
        }],
        mesh_flags: 0,
        markers: Vec::new(),
        light_markers: Vec::new(),
    };
    Env {
        world: Box::new(move |root, _| {
            let mut w = (looks_env().world)(root, "L4RA")?;
            w.solids = vec![solid("XC_CONE_01"), solid("XB_BARRIER_03"), solid("XS_SIGN_STOP")];
            let place = |solid| ob_assets::world::Placement {
                solid,
                low_solid: None,
                mid_solid: None,
                transform: glam::Mat4::IDENTITY,
                section: 1,
                flags: 0,
                cull_radius: 5.0,
            };
            w.placements = vec![place(0), place(0), place(1), place(2)];
            Ok(w)
        }),
        ..env()
    }
}

#[test]
fn the_list_and_find_commands_read_what_the_window_reads() {
    let (s, dir) = fixture("cli-lists", false);
    let e = lists_env();
    let cases: &[(&str, &[&str], i32)] = &[
        ("props-solids", &["props", "solids"], cli::OK),
        ("props-solids-filter", &["props", "solids", "--filter", "barrier"], cli::OK),
        ("props-solids-category", &["props", "solids", "--category", "signs"], cli::OK),
        ("props-solids-near-miss", &["props", "solids", "--filter", "barier"], cli::OK),
        ("props-solids-bad-category", &["props", "solids", "--category", "barier"], cli::USAGE),
        ("race-tracks", &["race", "tracks"], cli::OK),
        ("race-tracks-other-region", &["race", "tracks", "--region", "L4RB"], cli::OK),
        ("looks-find", &["looks", "find", "road"], cli::OK),
        ("looks-find-hash", &["looks", "find", "--text", "0x0ABC"], cli::OK),
        ("looks-find-near-miss", &["looks", "find", "raod"], cli::OK),
        ("looks-find-no-text", &["looks", "find"], cli::USAGE),
        ("game-find", &["game", "find", "--game", "<mod>"], cli::OK),
        ("game-find-missing-folder", &["game", "find", "--game", "<mod>/nowhere"], cli::NO_GAME),
        ("unknown-command-near-miss", &["looks", "fnd"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    // The prop browser's list and the command give the same solids.
    let (_, out, _) = run(&["props", "solids", "--category", "knock-over", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["count"], 0, "nothing in the fixture world is knocked over");
    // Without the game the lists say so and exit 4; the tool needs no mod for them.
    for w in [&["props", "solids"][..], &["race", "tracks"], &["looks", "find", "road"], &["game", "find"]] {
        assert_eq!(run(w, &dir, &no_game()).0, cli::NO_GAME, "{w:?}");
    }
    // The plain text names the near miss.
    let (code, out, _) = run(&["props", "solids", "--filter", "barier"], &dir, &e);
    assert_eq!(code, cli::OK);
    assert!(out.contains("Did you mean `barrier`?"), "{out}");
}

/// Run files in the mod's editor folder, as the window's Runs workspace keeps them.
fn put_runs(dir: &Path) {
    use ob_studio::runs::{fixtures, library};
    let runs = dir.join(store::EDITOR_DIR).join("runs");
    let text = |seed, prop_crash| -> String {
        fixtures::lines(seed, prop_crash, false).iter().map(|l| l.write() + "\n").collect()
    };
    library::save(&runs, "seed1", &text(1, true)).unwrap();
    library::save(&runs, "seed2", &text(2, false)).unwrap();
}

/// A run recorded with the drive channels and the hash of every tick (docs/modding/asset-format/runs.md, 3.3): its
/// telemetry has the gear and the pedals, and a second run names the tick it parted at.
#[test]
fn the_runs_commands_show_the_drive_channels_and_the_tick_two_runs_part_at() {
    use ob_studio::runs::{fixtures, library};
    let (s, dir) = fixture("cli-runs-drive", false);
    let e = env();
    let runs = dir.join(store::EDITOR_DIR).join("runs");
    let text = |seed, parts_at| -> String { fixtures::driven(seed, parts_at).iter().map(|l| l.write() + "\n").collect() };
    library::save(&runs, "drive1", &text(1, 70)).unwrap();
    library::save(&runs, "drive2", &text(2, 70)).unwrap();
    library::save(&runs, "drive3", &text(3, 1000)).unwrap();
    let cases: &[(&str, &[&str], i32)] = &[
        ("runs-telemetry-drive", &["runs", "telemetry", "--mod", "<mod>", "--run", "drive1", "--car", "0"], cli::OK),
        ("runs-compare-tick", &["runs", "compare", "--mod", "<mod>", "--run", "drive1", "--with", "drive2"], cli::OK),
        ("runs-check-drive", &["runs", "check", "--mod", "<mod>", "--run", "drive1"], cli::OK),
        ("runs-check-other-race", &["runs", "check", "--mod", "<mod>", "--run", "drive1", "--race", "elsewhere"], cli::OK),
        ("runs-check-incomplete", &["runs", "check", "--mod", "<mod>", "--run", "cut"], cli::FAILED),
    ];
    let cut: String = text(4, 1000).lines().filter(|l| !l.starts_with("END")).map(|l| format!("{l}\n")).collect();
    library::save(&runs, "cut", &cut).unwrap();
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let (code, out, _) = run(&["runs", "compare", "--mod", "<mod>", "--run", "drive1", "--with", "drive3", "--json"], &dir, &e);
    assert_eq!(code, cli::OK);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["hash_tick"], 70, "the tick itself: the hash is carried every tick");
    let (_, out, _) = run(&["runs", "compare", "--mod", "<mod>", "--run", "drive1", "--with", "drive3", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["hash_tick"], 70);
    let (_, out, _) = run(&["runs", "compare", "--mod", "<mod>", "--run", "drive3", "--with", "drive3", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert!(doc["hash_tick"].is_null() && doc["same"] == true);
}

/// The difference report: two runs of one drive that differ in one planted field (the throttle at tick 100, or a
/// car's side position from tick 300) name that tick, part and field; two identical runs and two state files that are
/// no state files say so.
#[test]
fn runs_diff_names_the_tick_the_part_and_the_field_where_two_runs_part() {
    use ob_studio::runs::{fixtures, library};
    use ob_studio::runs::format::Line;
    let (s, dir) = fixture("cli-runs-diff", false);
    let e = env();
    let runs = dir.join(store::EDITOR_DIR).join("runs");
    let save = |name: &str, edit: &dyn Fn(&mut Line)| {
        let text: String = fixtures::sprint(20.0, 0.0, 6)
            .into_iter()
            .map(|mut l| {
                if let Line::Hash { tick, root, .. } = &mut l {
                    *root = Some(*tick * 7);
                }
                edit(&mut l);
                l.write() + "\n"
            })
            .collect();
        library::save(&runs, name, &text).unwrap();
    };
    save("same1", &|_| {});
    save("same2", &|_| {});
    save("input100", &|l| {
        if let Line::Input(i) = l
            && i.tick == 100
        {
            i.throttle = 0.5;
        }
    });
    save("side300", &|l| {
        if let Line::Frame(f) = l
            && f.tick >= 300
        {
            f.cars[0].position.y = 3.0;
        }
    });
    let words = |a: &'static str, b: &'static str| -> Vec<&'static str> { vec!["runs", "diff", "--mod", "<mod>", "--run", a, "--with", b] };
    let cases: &[(&str, Vec<&str>, i32)] = &[
        ("runs-diff-same", words("same1", "same2"), cli::OK),
        ("runs-diff-input", words("same1", "input100"), cli::OK),
        ("runs-diff-field", words("same1", "side300"), cli::OK),
        ("runs-diff-no-run", words("same1", "nothing"), cli::FAILED),
        ("runs-diffstates-no-file", vec!["runs", "diffstates", "--state", "<mod>/none.state", "--with", "<mod>/none.state"], cli::FAILED),
    ];
    for (case, w, code) in cases {
        assert_eq!(golden(case, w, &s, &dir, &e), *code, "{case}");
    }
    let (_, out, _) = run(&["runs", "diff", "--mod", "<mod>", "--run", "same1", "--with", "input100", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((doc["tick"].as_u64(), doc["same"].as_bool()), (Some(100), Some(false)));
    assert_eq!((doc["changes"][0]["part"].as_str(), doc["changes"][0]["field"].as_str()), (Some("Your input"), Some("throttle")));
    let (_, out, _) = run(&["runs", "diff", "--mod", "<mod>", "--run", "same1", "--with", "side300", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!((doc["tick"].as_u64(), doc["changes"][0]["field"].as_str()), (Some(300), Some("position y")));
    let (_, out, _) = run(&["runs", "diff", "--mod", "<mod>", "--run", "same1", "--with", "same2", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert!(doc["same"] == true && doc["tick"].is_null() && doc["hash_tick"].is_null());
}

/// A run recorded with the AI channel (docs/modding/asset-format/runs.md, 3.3): what each racer did, and the same
/// numbers from a run without it as a refusal that says how to get them.
#[test]
fn runs_ai_gives_each_racers_actions_and_refuses_a_run_without_the_channel() {
    use ob_studio::runs::{fixtures, library};
    let (s, dir) = fixture("cli-runs-ai", false);
    let e = env();
    put_runs(&dir);
    let runs = dir.join(store::EDITOR_DIR).join("runs");
    let text: String = fixtures::ai_lines(1).iter().map(|l| l.write() + "\n").collect();
    library::save(&runs, "ai1", &text).unwrap();
    let cases: &[(&str, &[&str], i32)] = &[
        ("runs-ai", &["runs", "ai", "--mod", "<mod>", "--run", "ai1"], cli::OK),
        ("runs-ai-car", &["runs", "ai", "--mod", "<mod>", "--run", "ai1", "--car", "2"], cli::OK),
        ("runs-ai-player-has-none", &["runs", "ai", "--mod", "<mod>", "--run", "ai1", "--car", "0"], cli::FAILED),
        ("runs-ai-none", &["runs", "ai", "--mod", "<mod>", "--run", "seed1"], cli::FAILED),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let (_, out, _) = run(&["runs", "ai", "--mod", "<mod>", "--run", "ai1", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["car"], 1);
    let words: Vec<&str> = doc["actions"].as_array().unwrap().iter().map(|a| a["word"].as_str().unwrap()).collect();
    assert_eq!(words, ["just-drive", "pass", "block"]);
}

/// A test run's performance trace (the game's Chrome trace, docs/modding/studio.md, "Runs"): frame times and the
/// spans, and the same file written out whole for a profiler.
#[test]
fn runs_perf_reads_the_trace_beside_a_run_and_exports_it_for_a_profiler() {
    use ob_studio::runs::{library, perf};
    let (s, dir) = fixture("cli-runs-perf", false);
    let e = env();
    put_runs(&dir);
    let runs = dir.join(store::EDITOR_DIR).join("runs");
    // The game never closes the array: the trace here is left open too.
    std::fs::write(library::trace_path(&runs, "seed1"), perf::sample(200, 16.0, 120)).unwrap();
    let out_file = dir.join("seed1-profile.json");
    let to = out_file.to_string_lossy().to_string();
    let cases: &[(&str, &[&str], i32)] = &[
        ("runs-perf", &["runs", "perf", "--mod", "<mod>", "--run", "seed1", "--worst", "3"], cli::OK),
        ("runs-perf-no-trace", &["runs", "perf", "--mod", "<mod>", "--run", "seed2"], cli::FAILED),
        ("runs-perf-no-run", &["runs", "perf", "--mod", "<mod>", "--run", "nothing"], cli::FAILED),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let export = ["runs", "profile", "--mod", "<mod>", "--run", "seed1", "--to", to.as_str()];
    assert_eq!(run(&export, &dir, &e).0, cli::OK);
    let written = std::fs::read_to_string(&out_file).unwrap();
    let json: Value = serde_json::from_str(&written).expect("a complete JSON array a profiler opens");
    assert_eq!(json.as_array().unwrap().iter().filter(|v| v["name"] == "frame").count(), 200);
    assert_eq!(run(&export, &dir, &e).0, cli::FAILED, "an existing file is not replaced");
    let again = ["runs", "profile", "--mod", "<mod>", "--run", "seed1", "--to", to.as_str(), "--overwrite"];
    assert_eq!(run(&again, &dir, &e).0, cli::OK);
    // A run's trace goes with it when it is renamed or deleted.
    assert_eq!(run(&["runs", "rename", "--mod", "<mod>", "--run", "seed1", "--to", "moved"], &dir, &e).0, cli::OK);
    assert!(library::trace_path(&runs, "moved").is_file() && !library::trace_path(&runs, "seed1").exists());
    assert_eq!(run(&["runs", "delete", "--mod", "<mod>", "--run", "moved"], &dir, &e).0, cli::OK);
    assert!(!library::trace_path(&runs, "moved").exists());
}

#[test]
fn the_runs_commands_read_and_change_the_runs_the_window_lists() {
    let (s, dir) = fixture("cli-runs", false);
    let e = env();
    put_runs(&dir);
    let cases: &[(&str, &[&str], i32)] = &[
        ("runs-list", &["runs", "list", "--mod", "<mod>"], cli::OK),
        ("runs-show", &["runs", "show", "--mod", "<mod>", "--run", "seed1"], cli::OK),
        ("runs-telemetry", &["runs", "telemetry", "--mod", "<mod>", "--run", "seed1", "--car", "2"], cli::OK),
        ("runs-telemetry-no-car", &["runs", "telemetry", "--mod", "<mod>", "--run", "seed1", "--car", "9"], cli::FAILED),
        ("runs-compare", &["runs", "compare", "--mod", "<mod>", "--run", "seed1", "--with", "seed2"], cli::OK),
        ("runs-findings", &["runs", "findings", "--mod", "<mod>", "--runs", "seed1,seed2"], cli::OK),
        ("runs-findings-missing", &["runs", "findings", "--mod", "<mod>", "--runs", "seed1,nothing"], cli::FAILED),
        ("runs-show-missing", &["runs", "show", "--mod", "<mod>", "--run", "nothing"], cli::FAILED),
        ("runs-show-bad-name", &["runs", "show", "--mod", "<mod>", "--run", "../x"], cli::USAGE),
        ("runs-rename", &["runs", "rename", "--mod", "<mod>", "--run", "seed2", "--to", "other"], cli::OK),
        ("runs-rename-taken", &["runs", "rename", "--mod", "<mod>", "--run", "seed1", "--to", "other"], cli::FAILED),
        ("runs-delete", &["runs", "delete", "--mod", "<mod>", "--run", "other"], cli::OK),
        ("runs-delete-gone", &["runs", "delete", "--mod", "<mod>", "--run", "other"], cli::FAILED),
        ("runs-dry-run-refused", &["runs", "delete", "--mod", "<mod>", "--run", "seed1", "--dry-run"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    // The telemetry is the window's: speed from the file, the racing line from the mod's race.
    let (_, out, _) = run(&["runs", "telemetry", "--mod", "<mod>", "--run", "seed1", "--car", "2", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert!(doc["lateral"].is_null(), "the run's race `r` is not in the mod: no line to measure from");
    assert_eq!(doc["speed"]["max"], 20.0);
    // Deleting left the other run alone.
    assert!(dir.join(store::EDITOR_DIR).join("runs").join("seed1.obrun").is_file());
    // The replay check of a run without inputs: refused in words, nothing started; a note needs a mark at its tick.
    let (code, out, _) = run(&["runs", "replay", "--mod", "<mod>", "--run", "seed1", "--game", "/nowhere", "--json"], &dir, &e);
    assert_eq!(code, cli::FAILED, "{out}");
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["error"]["reason"], "cannot_replay", "{doc}");
    assert!(doc["check"]["why"].as_str().unwrap().contains("not complete") || doc["check"]["why"].as_str().unwrap().contains("no inputs"), "{doc}");
    let (code, out, _) = run(&["runs", "note", "--mod", "<mod>", "--run", "seed1", "--tick", "5", "--text", "x", "--json"], &dir, &e);
    assert_eq!(code, cli::FAILED, "{out}");
    assert_eq!(serde_json::from_str::<Value>(&out).unwrap()["error"]["reason"], "no_mark");
}

/// A race from a run's line: one history step, a race that builds on the road and follows the line, the same
/// for the window (`runs race` is the command the Runs workspace's Make a race stands for).
#[test]
fn runs_race_makes_a_race_from_a_driven_line_in_one_step() {
    use ob_studio::runs::{fixtures, library};
    let (s, dir) = fixture("cli-runs-race", false);
    let e = env();
    let runs = dir.join(store::EDITOR_DIR).join("runs");
    let text = |length, track| -> String { fixtures::line(length, track).iter().map(|l| l.write() + "\n").collect() };
    library::save(&runs, "line", &text(390.0, 4001)).unwrap();
    library::save(&runs, "roam", &text(390.0, 0)).unwrap();
    library::save(&runs, "short", &text(60.0, 4001)).unwrap();
    let before = ob_map::tools::map::format::MapMod::parse(&text_of(&dir)).unwrap();
    let cases: &[(&str, &[&str], i32)] = &[
        ("runs-race", &["runs", "race", "--mod", "<mod>", "--run", "line", "--every", "100"], cli::OK),
        ("runs-race-roam-needs-a-track", &["runs", "race", "--mod", "<mod>", "--run", "roam"], cli::FAILED),
        ("runs-race-short", &["runs", "race", "--mod", "<mod>", "--run", "short"], cli::FAILED),
        ("runs-race-missing", &["runs", "race", "--mod", "<mod>", "--run", "nothing"], cli::FAILED),
        ("runs-race-bad-step", &["runs", "race", "--mod", "<mod>", "--run", "line", "--every", "5"], cli::FAILED),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let after = ob_map::tools::map::format::MapMod::parse(&text_of(&dir)).unwrap();
    assert_eq!(after.races.len(), before.races.len() + 1, "one race, nothing else");
    let made = after.races.iter().find(|r| r.id == "from-line").expect("the race");
    let xs: Vec<f32> = made.checkpoints.iter().map(|c| c.x).collect();
    assert_eq!(xs, vec![0.0, 100.0, 200.0, 300.0, 390.0]);
    assert_eq!((made.track, made.kind, made.name.as_str()), (4001, ob_map::tools::map::format::RaceKind::Sprint, "From line"));
    // Without a step the road's junctions decide (this road has none): the start and the end.
    let (code, out, _) = run(&["runs", "race", "--mod", "<mod>", "--run", "line", "--id", "plain", "--json"], &dir, &e);
    assert_eq!(code, cli::OK, "{out}");
    let after = ob_map::tools::map::format::MapMod::parse(&text_of(&dir)).unwrap();
    assert_eq!(after.races.iter().find(|r| r.id == "plain").unwrap().checkpoints.len(), 2);
    // A taken id is refused.
    let (code, _, _) = run(&["runs", "race", "--mod", "<mod>", "--run", "line", "--id", "plain"], &dir, &e);
    assert_eq!(code, cli::FAILED);
}

#[test]
fn the_data_commands_read_the_grid_and_write_cells_as_undo_steps() {
    let (s, dir) = fixture("cli-data", true);
    let e = env();
    let key = "docks:sprint";
    let set = |v: &'static str| ["data", "set", "--mod", "<mod>", "--kind", "race", "--row", key, "--field", "name", "--value", v];
    let cases: &[(&str, &[&str], i32)] = &[
        ("data-kinds", &["data", "kinds", "--mod", "<mod>"], cli::OK),
        ("data-show-race", &["data", "show", "--mod", "<mod>", "--kind", "race"], cli::OK),
        ("data-show-search", &["data", "show", "--mod", "<mod>", "--kind", "race", "--search", "short"], cli::OK),
        ("data-show-sorted", &["data", "show", "--mod", "<mod>", "--kind", "race", "--sort", "name", "--desc"], cli::OK),
        ("data-show-filter", &["data", "show", "--mod", "<mod>", "--kind", "race", "--filter", "name=sprint"], cli::OK),
        ("data-show-bad-kind", &["data", "show", "--mod", "<mod>", "--kind", "rac"], cli::USAGE),
        ("data-show-bad-column", &["data", "show", "--mod", "<mod>", "--kind", "race", "--sort", "colour"], cli::USAGE),
        ("data-set-dry-run", &[&set("Docks run")[..], &["--dry-run"]].concat(), cli::OK),
        ("data-set", &set("Docks run"), cli::OK),
        ("data-set-unchanged", &set("Docks run"), cli::OK),
        ("data-set-read-only-column", &["data", "set", "--mod", "<mod>", "--kind", "race", "--row", key, "--field", "checkpoints", "--value", "3"], cli::FAILED),
        ("data-set-bad-value", &["data", "set", "--mod", "<mod>", "--kind", "race", "--row", key, "--field", "laps", "--value", "many"], cli::FAILED),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    // The cell is the race's name, in one history step the window shows and can undo.
    assert!(text(&dir).contains("name = Docks run"));
    let (_, out, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    assert!(out.contains("Docks run") || out.contains("Rename"), "{out}");
}

#[test]
fn data_export_and_import_round_trip_a_table_as_one_undo_step() {
    let (s, dir) = fixture("cli-data-csv", true);
    let e = env();
    let file = dir.join("out").join("races.csv");
    let f = file.to_string_lossy().to_string();
    let export = ["data", "export", "--mod", "<mod>", "--kind", "race", "--to", f.as_str()];
    let import = ["data", "import", "--mod", "<mod>", "--kind", "race", "--from", f.as_str()];
    assert_eq!(golden("data-export", &export, &s, &dir, &e), cli::OK);
    let csv = std::fs::read_to_string(&file).unwrap();
    assert!(csv.starts_with("row,name,type,track,laps,backward,checkpoints\n"), "{csv}");
    // Nothing changed in the file: nothing is made.
    let before = text(&dir);
    assert_eq!(golden("data-import-unchanged", &import, &s, &dir, &e), cli::OK);
    assert_eq!(text(&dir), before);
    // A name changed in the file is one step; a bad cell refuses the whole file.
    std::fs::write(&file, csv.replacen("docks:sprint,Sprint", "docks:sprint,\"Docks, run\"", 1)).unwrap();
    assert_eq!(golden("data-import", &import, &s, &dir, &e), cli::OK);
    assert!(text(&dir).contains("Docks, run"));
    let now = text(&dir);
    std::fs::write(&file, csv.replace(",no,", ",maybe,")).unwrap();
    assert_eq!(golden("data-import-bad-value", &import, &s, &dir, &e), cli::FAILED);
    assert_eq!(text(&dir), now);
    // Never into the game's folder.
    let in_game = ["data", "export", "--mod", "<mod>", "--kind", "race", "--to", "game/x.csv"];
    assert_eq!(run(&in_game, &dir, &e).0, cli::FAILED);
}

#[test]
fn the_browser_commands_read_the_regions_index() {
    let (s, dir) = fixture("cli-browser", false);
    let e = lists_env();
    let cases: &[(&str, &[&str], i32)] = &[
        ("browser-search", &["browser", "search"], cli::OK),
        ("browser-search-words", &["browser", "search", "cone"], cli::OK),
        ("browser-search-models", &["browser", "search", "--text", "x", "--kind", "models", "--category", "signs"], cli::OK),
        ("browser-search-textures", &["browser", "search", "--kind", "textures", "--textures", "unused"], cli::OK),
        ("browser-search-bad-kind", &["browser", "search", "--kind", "model"], cli::USAGE),
        ("browser-used", &["browser", "used", "cone"], cli::OK),
        ("browser-used-none", &["browser", "used", "zebra"], cli::OK),
        ("browser-used-no-text", &["browser", "used"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    for w in [&["browser", "search"][..], &["browser", "used", "cone"]] {
        assert_eq!(run(w, &dir, &no_game()).0, cli::NO_GAME, "{w:?}");
    }
}

#[test]
fn collision_show_counts_what_each_mode_of_the_layer_draws() {
    let (s, dir) = fixture("cli-collision", false);
    let e = lists_env();
    let cases: &[(&str, &[&str], i32)] = &[
        ("collision-show", &["collision", "show"], cli::OK),
        ("collision-show-invisible", &["collision", "show", "--mode", "invisible"], cli::OK),
        ("collision-show-off", &["collision", "show", "--mode", "off", "--mod", "<mod>"], cli::OK),
        ("collision-show-bad-mode", &["collision", "show", "--mode", "some"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    assert_eq!(run(&["collision", "show"], &dir, &no_game()).0, cli::NO_GAME);
}

/// A region with one model that has real geometry (two parts) for the export and import commands.
fn model_env() -> Env {
    use ob_formats::formats::solid::{Material, Solid, Vertex};
    let v = |p: [f32; 3], uv: [f32; 2]| Vertex { position: p, color: [255; 4], uv };
    let solid = Solid {
        name: "XC_CONE_01".into(),
        hash: 0x55,
        bbox_min: [0.0; 3],
        bbox_max: [1.0, 1.0, 2.0],
        textures: vec![0x0000_0ABC, 0x0000_0ABD],
        vertices: vec![
            v([0.0, 0.0, 0.0], [0.0, 0.0]),
            v([1.0, 0.0, 0.0], [1.0, 0.0]),
            v([1.0, 1.0, 2.0], [1.0, 1.0]),
            v([0.0, 1.0, 2.0], [0.0, 1.0]),
        ],
        normals: Vec::new(),
        light_materials: Vec::new(),
        indices: vec![0, 1, 2, 0, 2, 3],
        materials: vec![
            Material { texture_slot: 0, light_material: 0xFF, first_index: 0, index_count: 3, flags: 0 },
            Material { texture_slot: 1, light_material: 0xFF, first_index: 3, index_count: 3, flags: 0 },
        ],
        mesh_flags: 0,
        markers: Vec::new(),
        light_markers: Vec::new(),
    };
    Env {
        world: Box::new(move |root, _| {
            let mut w = (looks_env().world)(root, "L4RA")?;
            w.solids = vec![solid.clone()];
            let place = ob_assets::world::Placement {
                solid: 0,
                low_solid: None,
                mid_solid: None,
                transform: glam::Mat4::IDENTITY,
                section: 1,
                flags: 0,
                cull_radius: 5.0,
            };
            w.placements = vec![place];
            // One animation that plays by itself, standing the cone's model on a turn.
            w.loops = vec![ob_assets::world::WorldLoop {
                id: 0x1234,
                transform: glam::Mat4::from_translation(glam::Vec3::new(10.0, 20.0, 0.0)),
                player: ob_assets::world::LoopPlayer { speed: 1.0, ..Default::default() },
                pieces: vec![ob_assets::world::LoopPiece { hash: 7, placement: 0, length: 90.0, ..Default::default() }],
                active: true,
                ..Default::default()
            }];
            Ok(w)
        }),
        ..env()
    }
}

#[test]
fn a_model_goes_out_as_gltf_and_an_edited_one_comes_back_as_a_mod_model() {
    let (s, dir) = fixture("cli-model", false);
    let e = model_env();
    // Out: the reference lands in the mod's work folder, marked; the game folder is never a target.
    assert_eq!(golden("browser-export", &["browser", "export", "cone", "--mod", "<mod>"], &s, &dir, &e), cli::OK);
    let reference = dir.join(".editor/reference");
    assert!(reference.join("XC_CONE_01.gltf").is_file() && reference.join("LOCAL-ONLY.txt").is_file());
    let r = run(&["browser", "export", "cone", "--mod", "<mod>", "--to", "game/models"], &dir, &e); assert_eq!(r.0, cli::FAILED, "{r:?}");
    assert_eq!(run(&["browser", "export", "zebra", "--mod", "<mod>"], &dir, &e).0, cli::FAILED);
    assert_eq!(run(&["browser", "export", "cone"], &dir, &e).0, cli::USAGE);

    // Back: the unedited file maps onto the two parts and stays on this computer.
    let file = reference.join("XC_CONE_01.gltf").to_string_lossy().into_owned();
    let imp = ["browser", "import", "--mod", "<mod>", "--file", file.as_str()];
    assert_eq!(golden("browser-import", &imp, &s, &dir, &e), cli::OK);
    assert!(dir.join(".editor/models/XC_CONE_01.gltf").is_file());
    assert!(dir.join(".editor/models/XC_CONE_01.model.toml").is_file());
    assert!(!dir.join("models").exists(), "a model from the game's files is never shared");
    // Own work: refused while the shape is the game's own and the file says so; accepted once edited.
    let own = [&imp[..], &["--own"]].concat();
    assert_eq!(golden("browser-import-own-refused", &own, &s, &dir, &e), cli::FAILED);
    let bin = reference.join("XC_CONE_01.bin");
    let mut b = std::fs::read(&bin).unwrap();
    b[0..4].copy_from_slice(&5.0f32.to_le_bytes());
    std::fs::write(&bin, b).unwrap();
    let mut g: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    g["asset"]["extras"] = serde_json::json!({ "model": "XC_CONE_01" });
    std::fs::write(&file, serde_json::to_vec_pretty(&g).unwrap()).unwrap();
    assert_eq!(golden("browser-import-own", &own, &s, &dir, &e), cli::OK);
    assert!(dir.join("models/XC_CONE_01.gltf").is_file());
    // Refusals say why: a model the file is not for, a part that is not the model's, no model named.
    assert_eq!(golden("browser-import-other-model", &[&imp[..], &["--model", "zebra"]].concat(), &s, &dir, &e), cli::FAILED);
    g["materials"][0]["name"] = serde_json::json!("CHROME");
    std::fs::write(&file, serde_json::to_vec_pretty(&g).unwrap()).unwrap();
    assert_eq!(golden("browser-import-unmapped", &imp, &s, &dir, &e), cli::FAILED);
    g["asset"].as_object_mut().unwrap().remove("extras");
    std::fs::write(&file, serde_json::to_vec_pretty(&g).unwrap()).unwrap();
    assert_eq!(run(&imp, &dir, &e).0, cli::USAGE);
    assert_eq!(run(&["browser", "import", "--mod", "<mod>"], &dir, &e).0, cli::USAGE);
    assert_eq!(run(&[&imp[..], &["--model", "cone"]].concat(), &dir, &no_game()).0, cli::NO_GAME);
}

/// The game's sounds and language files as the Browser's viewers read them: two banks, two languages.
fn sound(bank: &str, name: &str, samples: &[u32], playable: bool) -> Sound {
    Sound { bank: bank.into(), name: name.into(), samples: samples.to_vec(), rate: 22050, frames: 4, playable }
}

fn lines(t: &[(u32, &str)]) -> Vec<Line> {
    t.iter().map(|&(hash, text)| Line { hash, text: text.into() }).collect()
}

fn media() -> GivenMedia {
    GivenMedia {
        sounds: vec![
            sound("SOUND/FE/FE_MB.abk", "FE_MENU_CLICK", &[3], true),
            sound("SOUND/IG_GLOBAL/FX_MAIN_MEM_MB.abk", "FX_TURBO_01", &[0, 1], true),
            sound("SOUND/IG_GLOBAL/FX_MAIN_MEM_MB.abk", "FX_BLOWOFF", &[2], false),
        ],
        pcm: vec![("SOUND/IG_GLOBAL/FX_MAIN_MEM_MB.abk".into(), 0, Pcm { rate: 22050, samples: vec![0.0, 100.0, -100.0, 5.0] })],
        languages: vec![
            ("English".into(), lines(&[(0x10, "Press START"), (0x20, "Race Again")])),
            ("German".into(), lines(&[(0x10, "START dr\u{fc}cken"), (0x20, "Nochmal")])),
        ],
        items: { use ob_studio::browser::Kind; [Kind::Menus, Kind::Fonts, Kind::Magazines, Kind::Movies, Kind::Speech] }.into_iter().map(|k| (k, views::sample(k))).collect(),
        pictures: views::sample_pictures(),
        ..Default::default()
    }
}

fn media_env() -> Env {
    Env { media: Box::new(|_| Box::new(media())), ..model_env() }
}

#[test]
fn the_sound_and_string_commands_list_what_the_viewers_list() {
    let (s, dir) = fixture("cli-media", false);
    let e = media_env();
    let cases: &[(&str, &[&str], i32)] = &[
        ("browser-sounds", &["browser", "sounds"], cli::OK),
        ("browser-sounds-words", &["browser", "sounds", "fx main"], cli::OK),
        ("browser-sounds-none", &["browser", "sounds", "zebra"], cli::OK),
        ("browser-search-sounds", &["browser", "search", "--kind", "sounds", "turbo"], cli::OK),
        ("browser-strings", &["browser", "strings"], cli::OK),
        ("browser-strings-words", &["browser", "strings", "race"], cli::OK),
        ("browser-strings-german", &["browser", "strings", "--language", "ger"], cli::OK),
        ("browser-strings-hash", &["browser", "strings", "0x20"], cli::OK),
        ("browser-strings-bad-language", &["browser", "strings", "--language", "germn"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    // The command line reads the same sounds the viewer does: a hit per sound, in bank order.
    let (_, out, _) = run(&["browser", "sounds", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["count"], 3);
    assert_eq!(doc["hits"][1]["name"], "FX_TURBO_01");
    for w in [&["browser", "sounds"][..], &["browser", "strings"]] {
        assert_eq!(run(w, &dir, &no_game()).0, cli::NO_GAME, "{w:?}");
    }
}

#[test]
fn the_menu_font_animation_cover_movie_and_speech_commands_list_what_the_viewers_list() {
    let (s, dir) = fixture("cli-views", false);
    let e = media_env();
    let cases: &[(&str, &[&str], i32)] = &[
        ("browser-menus", &["browser", "menus"], cli::OK),
        ("browser-menus-words", &["browser", "menus", "drag"], cli::OK),
        ("browser-fonts", &["browser", "fonts"], cli::OK),
        ("browser-animations", &["browser", "animations"], cli::OK),
        ("browser-animations-none", &["browser", "animations", "zebra"], cli::OK),
        ("browser-magazines", &["browser", "magazines", "zoom"], cli::OK),
        ("browser-movies", &["browser", "movies"], cli::OK),
        ("browser-speech", &["browser", "speech", "keys 01"], cli::OK),
        ("browser-search-menus", &["browser", "search", "--kind", "menus", "main"], cli::OK),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    // Hits in the order the viewer lists them, each with its facts.
    let (_, out, _) = run(&["browser", "movies", "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["count"], 2);
    assert_eq!(doc["hits"][1]["file"], Value::Null, "a movie the folder lacks is listed and says so");
    assert!(doc["hits"][0]["rules"].as_array().unwrap().iter().any(|r| r["rule"] == "Skip"));
    // Nothing is read without a game folder (the animations come with a region's world).
    for w in [&["browser", "menus"][..], &["browser", "fonts"], &["browser", "magazines"], &["browser", "movies"], &["browser", "speech"]] {
        assert_eq!(run(w, &dir, &no_game()).0, cli::NO_GAME, "{w:?}");
    }
}

#[test]
fn a_sound_goes_out_as_a_marked_wav_and_never_into_the_game_folder() {
    let (s, dir) = fixture("cli-wav", false);
    let e = media_env();
    assert_eq!(golden("browser-wav", &["browser", "wav", "turbo", "--mod", "<mod>"], &s, &dir, &e), cli::OK);
    let out = dir.join(store::EDITOR_DIR).join("reference");
    let wav = std::fs::read(out.join("FX_MAIN_MEM_MB-FX_TURBO_01.wav")).unwrap();
    assert_eq!(&wav[..4], b"RIFF");
    assert_eq!(wav.len(), 44 + 8);
    assert!(std::fs::read_to_string(out.join("LOCAL-ONLY.txt")).unwrap().contains("local-only"));
    let r = run(&["browser", "wav", "turbo", "--mod", "<mod>", "--to", "game/sounds"], &dir, &e);
    assert_eq!(r.0, cli::FAILED, "{r:?}");
    // Not decodable, unknown, ambiguous and unplaced are told apart.
    assert_eq!(run(&["browser", "wav", "blowoff", "--mod", "<mod>"], &dir, &e).0, cli::FAILED);
    assert_eq!(run(&["browser", "wav", "zebra", "--mod", "<mod>"], &dir, &e).0, cli::FAILED);
    assert_eq!(run(&["browser", "wav", "fx", "--mod", "<mod>"], &dir, &e).0, cli::FAILED);
    assert_eq!(run(&["browser", "wav", "turbo"], &dir, &e).0, cli::USAGE);
}

#[test]
fn a_mesh_and_the_area_around_a_point_come_from_the_regions_models() {
    let (s, dir) = fixture("cli-mesh", false);
    let e = model_env();
    assert_eq!(golden("browser-mesh", &["browser", "mesh", "cone"], &s, &dir, &e), cli::OK);
    assert_eq!(run(&["browser", "mesh", "zebra"], &dir, &e).0, cli::FAILED);
    assert_eq!(golden("browser-area", &["browser", "area", "--at", "0,0,0", "--radius", "20", "--mod", "<mod>"], &s, &dir, &e), cli::OK);
    let out = dir.join(store::EDITOR_DIR).join("reference");
    let doc: Value = serde_json::from_slice(&std::fs::read(out.join("area-L4RA.gltf")).unwrap()).unwrap();
    assert_eq!(doc["asset"]["extras"]["origin"], "from-game-files");
    assert_eq!(doc["asset"]["extras"]["share"], "local-only");
    assert_eq!(doc["asset"]["extras"]["area"]["placements"], 1);
    // Far from the only placement nothing stands; a bad point, a huge radius and the game folder are refused.
    assert_eq!(run(&["browser", "area", "--at", "900,0,0", "--mod", "<mod>"], &dir, &e).0, cli::FAILED);
    assert_eq!(run(&["browser", "area", "--at", "1,2", "--mod", "<mod>"], &dir, &e).0, cli::USAGE);
    assert_eq!(run(&["browser", "area", "--at", "0,0,0", "--radius", "9000", "--mod", "<mod>"], &dir, &e).0, cli::FAILED);
    assert_eq!(run(&["browser", "area", "--at", "0,0,0", "--to", "game/area"], &dir, &e).0, cli::FAILED);
    assert_eq!(run(&["browser", "area", "--mod", "<mod>"], &dir, &e).0, cli::USAGE);
}

/// Two car records, as the game's file stores them (a name and a mass; the rest zero).
fn car_env() -> Env {
    use ob_asset_format::records as rec;
    let car = |name: &str, mass: f64| {
        let mut r = vec![0u8; rec::CAR_SIZE];
        r[..name.len()].copy_from_slice(name.as_bytes());
        rec::write(rec::field(rec::CAR, "mass").unwrap(), &mut r, mass);
        r
    };
    let records = vec![car("ALPHA", 1.25), car("BRAVO", 1.5)];
    Env { records: Box::new(move |_, kind| Ok(if kind == rec::CAR { records.clone() } else { Vec::new() })), ..env() }
}

fn dyno_env() -> Env {
    use ob_asset_format::records as rec;
    let car = |name: &str, k: f64| {
        let mut r = vec![0u8; rec::CAR_SIZE];
        r[..name.len()].copy_from_slice(name.as_bytes());
        let mut set = |key: &str, v: f64| rec::write(rec::field(rec::CAR, key).unwrap(), &mut r, v);
        set("engine.idle_rpm", 900.0);
        set("engine.redline_rpm", 7000.0 * k);
        set("engine.max_rpm", 7600.0 * k);
        for i in 0..9 {
            set(&format!("engine.torque.{i}"), (0.125 + 0.0625 * i as f64) * k);
        }
        set("gearbox.gears", 3.0);
        for g in 1..=3 {
            set(&format!("gearbox.ratio.{g}"), 4.0 - g as f64);
        }
        set("gearbox.final_drive_rear", 3.5);
        set("gearbox.rear_split", 1.0);
        set("wheel.rr.radius", 0.3125);
        r
    };
    let records = vec![car("ALPHA", 1.0), car("BRAVO", 1.5)];
    Env { records: Box::new(move |_, kind| Ok(if kind == rec::CAR { records.clone() } else { Vec::new() })), ..env() }
}

#[test]
fn the_dyno_reads_a_car_and_holds_edits_to_the_games_range_until_the_mod_opts_in() {
    let (s, dir) = fixture("cli-dyno", false);
    let e = dyno_env();
    let set = |v: &'static str| ["dyno", "set", "--mod", "<mod>", "--car", "ALPHA", "--field", "engine.torque.4", "--value", v];
    let cases: &[(&str, &[&str], i32)] = &[
        ("dyno-show", &["dyno", "show", "--mod", "<mod>", "--car", "ALPHA", "--steps", "4"], cli::OK),
        ("dyno-show-no-car", &["dyno", "show", "--mod", "<mod>", "--car", "NOPE"], cli::USAGE),
        ("dyno-set-dry-run", &[&set("0.4")[..], &["--dry-run"]].concat(), cli::OK),
        ("dyno-set", &set("0.4"), cli::OK),
        ("dyno-set-beyond-the-cars", &set("0.9"), cli::FAILED),
        ("dyno-set-bad-field", &["dyno", "set", "--mod", "<mod>", "--car", "ALPHA", "--field", "mass", "--value", "1"], cli::USAGE),
        ("dyno-beyond-on", &["dyno", "beyond", "--mod", "<mod>", "--state", "on"], cli::OK),
        ("dyno-set-after-opt-in", &set("0.9"), cli::OK),
        ("dyno-show-beyond", &["dyno", "show", "--mod", "<mod>", "--car", "ALPHA", "--steps", "4"], cli::OK),
        ("dyno-beyond-off", &["dyno", "beyond", "--mod", "<mod>", "--state", "off"], cli::OK),
        ("dyno-beyond-bad-state", &["dyno", "beyond", "--mod", "<mod>", "--state", "maybe"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let file = std::fs::read_to_string(dir.join("records/car.toml")).unwrap();
    assert!(file.contains("engine.torque.4") && !file.contains("beyond_limits"), "{file}");
    let (_, out, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    assert!(out.contains("Beyond the original's limits on") && out.contains("ALPHA engine.torque.4 0.4"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// One career event as the game's file stores it (its name after the record's bytes).
fn event_env() -> Env {
    use ob_asset_format::records as rec;
    let mut e = vec![0u8; rec::EVENT_SIZE];
    e[0x30..0x34].copy_from_slice(&1500u32.to_le_bytes());
    e[0x7D] = 3;
    e.extend_from_slice(b"S2_CIRCUIT_3");
    Env { records: Box::new(move |_, kind| Ok(if kind == rec::EVENT { vec![e.clone()] } else { Vec::new() })), ..env() }
}

#[test]
fn career_values_the_original_was_not_traced_for_are_labelled_experimental_on_the_command_line() {
    let (_s, dir) = fixture("cli-career-experimental", false);
    let e = event_env();
    let show = |words: &[&str]| run(words, &dir, &e);
    // Which columns are labelled: the table lists them, and the JSON carries the flag on exactly those.
    let (code, out, _) = show(&["data", "show", "--mod", "<mod>", "--kind", "event"]);
    assert_eq!(code, cli::OK, "{out}");
    assert!(out.contains("experimental: race.0.laps, race.1.laps, race.2.laps, race.3.laps, traffic, throttle"), "{out}");
    assert!(!out.contains("experimental: purse") && !out.contains(", purse"), "{out}");
    let (_, json, _) = show(&["data", "show", "--mod", "<mod>", "--kind", "event", "--json"]);
    let v: Value = serde_json::from_str(&json).unwrap();
    let flagged: Vec<&str> =
        v["columns"].as_array().unwrap().iter().filter(|c| c["experimental"] == true).filter_map(|c| c["field"].as_str()).collect();
    assert_eq!(flagged, ["race.0.laps", "race.1.laps", "race.2.laps", "race.3.laps", "traffic", "throttle"]);
    // Narrowed to a traced column, there is no note.
    let (_, out, _) = show(&["data", "show", "--mod", "<mod>", "--kind", "event", "--columns", "purse"]);
    assert!(!out.contains("experimental"), "{out}");
    // A kind that is not the career's has no experimental column.
    let (_, out, _) = show(&["data", "kinds", "--mod", "<mod>"]);
    assert!(out.contains("throttle (experimental)") && !out.contains("purse (experimental)"), "{out}");
    // An edit of a traced value says nothing; an edit of an experimental one says so and names why.
    let set = |field: &str, value: &str| {
        run(&["data", "set", "--mod", "<mod>", "--kind", "event", "--row", "event:S2_CIRCUIT_3", "--field", field, "--value", value, "--dry-run"], &dir, &e)
    };
    let (code, out, _) = set("purse", "2000");
    assert_eq!(code, cli::OK, "{out}");
    assert!(!out.contains("experimental"), "{out}");
    let (code, out, _) = set("throttle", "9");
    assert_eq!(code, cli::OK, "{out}");
    assert!(out.contains("experimental: throttle: the AI throttle level"), "{out}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn bench_env() -> Env {
    use ob_asset_format::records as rec;
    let car = |name: &str, k: f64| {
        let mut r = vec![0u8; rec::CAR_SIZE];
        r[..name.len()].copy_from_slice(name.as_bytes());
        let mut set = |key: &str, v: f64| rec::write(rec::field(rec::CAR, key).unwrap(), &mut r, v);
        set("mass", 1.3);
        set("aero.drag", 0.0004);
        set("engine.idle_rpm", 900.0);
        set("engine.redline_rpm", 7000.0);
        set("engine.max_rpm", 7600.0);
        for i in 0..9 {
            set(&format!("engine.torque.{i}"), (0.18 + 0.02 * i as f64) * k);
        }
        set("gearbox.gears", 5.0);
        for g in 1..=5 {
            set(&format!("gearbox.ratio.{g}"), 4.0 - 0.6 * g as f64);
        }
        set("gearbox.final_drive_rear", 3.5);
        set("gearbox.final_drive_front", 3.5);
        set("gearbox.rear_split", 1.0);
        for w in ["fl", "fr", "rr", "rl"] {
            set(&format!("wheel.{w}.radius"), 0.32);
        }
        r
    };
    let records = vec![car("ALPHA", 1.0), car("BRAVO", 1.4)];
    Env { records: Box::new(move |_, kind| Ok(if kind == rec::CAR { records.clone() } else { Vec::new() })), ..env() }
}

#[test]
fn the_bench_works_a_launch_and_compares_cars_and_holds_the_mod_to_the_games_range() {
    let (s, dir) = fixture("cli-bench", false);
    let e = bench_env();
    let set = |v: &'static str| ["dyno", "set", "--mod", "<mod>", "--car", "ALPHA", "--field", "engine.torque.4", "--value", v];
    let cases: &[(&str, &[&str], i32)] = &[
        ("bench-launch", &["bench", "launch", "--mod", "<mod>", "--car", "ALPHA"], cli::OK),
        ("bench-launch-no-car", &["bench", "launch", "--mod", "<mod>", "--car", "NOPE"], cli::USAGE),
        ("bench-compare-same", &["bench", "compare", "--mod", "<mod>", "--car", "ALPHA"], cli::OK),
        ("dyno-set-for-bench", &set("0.33"), cli::OK),
        ("bench-compare-changed", &["bench", "compare", "--mod", "<mod>", "--car", "ALPHA"], cli::OK),
        ("bench-compare-other-car", &["bench", "compare", "--mod", "<mod>", "--car", "ALPHA", "--with", "BRAVO"], cli::OK),
        ("bench-compare-no-other", &["bench", "compare", "--mod", "<mod>", "--car", "ALPHA", "--with", "NOPE"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let (_, out, _) = run(&["bench", "launch", "--mod", "<mod>", "--car", "ALPHA", "--version", "original", "--json"], &dir, &e);
    let (_, mine, _) = run(&["bench", "launch", "--mod", "<mod>", "--car", "ALPHA", "--json"], &dir, &e);
    assert_ne!(out, mine, "the mod's stronger engine launches differently from the original");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bench_compares_two_runs_and_finds_the_broken_mod() {
    let (s, dir) = fixture("cli-bench-runs", false);
    let e = env();
    let runs = dir.join(store::EDITOR_DIR).join("runs");
    std::fs::create_dir_all(&runs).unwrap();
    for (name, mps, swerve) in [("slow", 20.0, 0.0), ("fast", 25.0, 3.0)] {
        let text: String = ob_studio::runs::fixtures::sprint(mps, swerve, 9).iter().map(|l| l.write() + "\n").collect();
        std::fs::write(runs.join(format!("{name}.obrun")), text).unwrap();
    }
    // Eight packs, the sixth holding residual data a mod pack may not.
    let mods = s.path().join("mods");
    let mut order = String::from("# Overbright mods v1\n");
    for i in (1..=8).rev() {
        let d = mods.join(format!("m{i}"));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("pack.toml"),
            format!("format = 2\nkind = \"mod\"\nid = \"m{i}\"\nname = \"m{i}\"\nversion = \"1.0.0\"\noverbright = \">=0.1\"\norigin = \"own-work\"\nshare = \"local-only\"\ncontents = [\"world\"]\naffects_play = true\n"),
        )
        .unwrap();
        if i == 6 {
            std::fs::create_dir_all(d.join("residual")).unwrap();
        }
        order += &format!("m{i}\n");
    }
    std::fs::write(mods.join("order.txt"), &order).unwrap();
    let before = std::fs::read(mods.join("order.txt")).unwrap();
    let mods_s = mods.to_string_lossy().to_string();
    let cases: &[(&str, Vec<&str>, i32)] = &[
        ("bench-runs", vec!["bench", "runs", "--mod", "<mod>", "--run-a", "slow", "--run-b", "fast"], cli::OK),
        ("bench-runs-same", vec!["bench", "runs", "--mod", "<mod>", "--run-a", "slow", "--run-b", "slow"], cli::OK),
        ("bench-runs-no-run", vec!["bench", "runs", "--mod", "<mod>", "--run-a", "slow", "--run-b", "nope"], cli::USAGE),
        ("bench-find", vec!["bench", "find", "--mod", "<mod>", "--mods", &mods_s], cli::OK),
        ("bench-find-bad-problem", vec!["bench", "find", "--mod", "<mod>", "--mods", &mods_s, "--problem", "x"], cli::USAGE),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let (_, out, _) = run(&["bench", "find", "--mod", "<mod>", "--mods", &mods_s, "--json"], &dir, &e);
    assert!(out.contains("\"mods\": [\n        \"m6\"") || out.contains("m6"), "{out}");
    assert_eq!(std::fs::read(mods.join("order.txt")).unwrap(), before, "the player's order is as it was");
}

#[test]
fn the_car_records_are_data_rows_whose_edits_are_overlay_steps() {
    let (s, dir) = fixture("cli-cars", false);
    let e = car_env();
    let set = |f: &'static str, v: &'static str| ["data", "set", "--mod", "<mod>", "--kind", "car", "--row", "car:ALPHA", "--field", f, "--value", v];
    let cases: &[(&str, &[&str], i32)] = &[
        ("data-show-car", &["data", "show", "--mod", "<mod>", "--kind", "car", "--columns", "mass,suv,rim.size"], cli::OK),
        ("data-set-car-dry-run", &[&set("mass", "1.4")[..], &["--dry-run"]].concat(), cli::OK),
        ("data-set-car", &set("mass", "1.4"), cli::OK),
        ("data-set-car-unchanged", &set("mass", "1.4"), cli::OK),
        ("data-set-car-out-of-range", &set("brake.balance", "1.5"), cli::FAILED),
        ("data-set-car-bad-column", &set("colour", "1"), cli::USAGE),
        ("data-show-car-after", &["data", "show", "--mod", "<mod>", "--kind", "car", "--columns", "mass", "--filter", "mass=1.4"], cli::OK),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let file = std::fs::read_to_string(dir.join("records/car.toml")).unwrap();
    assert!(file.contains("record = \"ALPHA\"") && file.contains("value = 1.4") && file.contains("guard = 1.25"), "{file}");
    // One history step; the game's records are untouched by the mod folder.
    let (_, out, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    assert!(out.contains("ALPHA mass 1.4"), "{out}");
    // Without a game folder the car kind says so.
    let (code, _, _) = run(&["data", "show", "--mod", "<mod>", "--kind", "car", "--json"], &dir, &no_game());
    assert_eq!(code, cli::NO_GAME);
}

#[test]
fn add_on_parts_are_added_listed_and_removed_as_steps_with_the_loaders_refusals() {
    let (s, dir) = fixture("cli-parts", false);
    let e = car_env();
    let add = |name: &'static str, car: &'static str, slot: &'static str| ["cars", "part", "add", "--mod", "<mod>", "--car", car, "--slot", slot, "--name", name, "--copy_of", "0x1A2B3C4D"];
    let cases: &[(&str, &[&str], i32)] = &[
        ("cars-part-add-dry-run", &[&add("OB HOOD", "ALPHA", "9")[..], &["--dry-run"]].concat(), cli::OK),
        ("cars-part-add", &add("OB HOOD", "ALPHA", "9"), cli::OK),
        ("cars-part-add-twice", &add("OB HOOD", "BRAVO", "9"), cli::USAGE),
        ("cars-part-add-no-car", &add("OB WING", "NOPE", "12"), cli::USAGE),
        ("cars-part-add-bad-slot", &add("OB WING", "ALPHA", "999"), cli::USAGE),
        ("cars-part-show", &["cars", "show", "--mod", "<mod>"], cli::OK),
        ("cars-part-remove-unknown", &["cars", "part", "remove", "--mod", "<mod>", "--name", "NOPE"], cli::USAGE),
        ("cars-part-remove", &["cars", "part", "remove", "--mod", "<mod>", "--name", "OB HOOD"], cli::OK),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    assert!(!dir.join("cars/parts.toml").exists(), "the last part took the file with it");
    let (_, out, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    assert!(out.contains("Add part OB HOOD") && out.contains("Remove part OB HOOD"), "{out}");
}

#[test]
fn an_added_cars_unlock_is_set_shown_and_cleared_as_steps() {
    let (s, dir) = fixture("cli-unlock", false);
    let e = car_env();
    let cases: &[(&str, &[&str], i32)] = &[
        ("cars-add-unlock", &["cars", "add", "--mod", "<mod>", "--name", "OB_CAR", "--from", "ALPHA", "--unlock", "S2_CIRCUIT_3"], cli::OK),
        ("cars-unlock-show", &["cars", "show", "--mod", "<mod>"], cli::OK),
        ("cars-unlock-dry-run", &["cars", "unlock", "--mod", "<mod>", "--name", "OB_CAR", "--event", "S3_SPRINT_1", "--dry-run"], cli::OK),
        ("cars-unlock-set", &["cars", "unlock", "--mod", "<mod>", "--name", "OB_CAR", "--event", "S3_SPRINT_1"], cli::OK),
        ("cars-unlock-same", &["cars", "unlock", "--mod", "<mod>", "--name", "OB_CAR", "--event", "S3_SPRINT_1"], cli::OK),
        ("cars-unlock-unknown-car", &["cars", "unlock", "--mod", "<mod>", "--name", "NOPE", "--event", "S3_SPRINT_1"], cli::USAGE),
        ("cars-unlock-clear", &["cars", "unlock", "--mod", "<mod>", "--name", "OB_CAR"], cli::OK),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let file = std::fs::read_to_string(dir.join("cars/added.toml")).unwrap();
    assert!(file.contains("name = \"OB_CAR\"") && !file.contains("unlock"), "{file}");
    let (_, out, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    assert!(out.contains("Set the unlock of car OB_CAR"), "{out}");
}

#[test]
fn an_added_cars_engine_and_times_are_set_shown_and_cleared_as_steps() {
    let (s, dir) = fixture("cli-tables", false);
    let e = car_env();
    let cases: &[(&str, &[&str], i32)] = &[
        ("cars-add-tables", &["cars", "add", "--mod", "<mod>", "--name", "OB_CAR", "--from", "ALPHA", "--engine", "alpha", "--zero-60", "0.95"], cli::OK),
        ("cars-tables-show", &["cars", "show", "--mod", "<mod>"], cli::OK),
        ("cars-engine-unknown", &["cars", "engine", "--mod", "<mod>", "--name", "OB_CAR", "--engine", "NOPE"], cli::USAGE),
        ("cars-engine-same", &["cars", "engine", "--mod", "<mod>", "--name", "OB_CAR", "--engine", "ALPHA"], cli::OK),
        ("cars-engine-clear", &["cars", "engine", "--mod", "<mod>", "--name", "OB_CAR"], cli::OK),
        ("cars-times-set", &["cars", "times", "--mod", "<mod>", "--name", "OB_CAR", "--zero-60", "0.9", "--zero-100", "1.1"], cli::OK),
        ("cars-times-bad", &["cars", "times", "--mod", "<mod>", "--name", "OB_CAR", "--zero-60", "0"], cli::USAGE),
        ("cars-times-unknown-car", &["cars", "times", "--mod", "<mod>", "--name", "NOPE", "--zero-60", "1"], cli::USAGE),
        ("cars-times-dry-run", &["cars", "times", "--mod", "<mod>", "--name", "OB_CAR", "--dry-run"], cli::OK),
        ("cars-times-clear", &["cars", "times", "--mod", "<mod>", "--name", "OB_CAR"], cli::OK),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
        let file = std::fs::read_to_string(dir.join("cars/added.toml")).unwrap();
        if *case == "cars-times-dry-run" {
            assert!(file.contains("zero_60_factor = 0.9\nzero_100_factor = 1.1\n") && !file.contains("engine"), "{file}");
        }
    }
    let file = std::fs::read_to_string(dir.join("cars/added.toml")).unwrap();
    assert!(file.contains("name = \"OB_CAR\"") && !file.contains("factor"), "{file}");
    let (_, out, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    assert!(out.contains("Set the engine of car OB_CAR") && out.contains("Set the 0-60 factors of car OB_CAR"), "{out}");
}

/// With the game's own files: an engine is one of the racers (a traffic car or an unknown name is refused, nothing
/// written), and the bench works out the added car's times with its own factors.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_added_cars_engine_and_times_with_the_games_cars() {
    let root = std::env::var("NFSU2_ROOT").unwrap();
    let (_s, dir) = fixture("cli-tables-real", false);
    let e = Env::system();
    let go = |w: &[&str]| {
        let mut w = w.to_vec();
        w.extend(["--mod", "<mod>", "--game", &root, "--json"]);
        run(&w, &dir, &e)
    };
    for bad in ["TAXI", "NOPE"] {
        let (code, out, err) = go(&["cars", "add", "--name", "OB_CAR", "--from", "PEUGOT", "--engine", bad]);
        assert!(code == cli::USAGE && format!("{out}{err}").contains(&format!("no car {bad} with an engine sound")), "{out}{err}");
        assert!(!dir.join("cars/added.toml").exists(), "nothing written");
    }
    let (code, out, err) = go(&["cars", "add", "--name", "OB_CAR", "--from", "PEUGOT", "--engine", "rx7", "--zero-60", "0.5"]);
    assert_eq!(code, cli::OK, "{out}{err}");
    let launch = |car: &str| -> (f64, f64) {
        let (code, out, err) = go(&["bench", "launch", "--car", car]);
        assert_eq!(code, cli::OK, "{out}{err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        let v = v.get("result").unwrap_or(&v).clone();
        (v["zero_60"].as_f64().unwrap(), v["zero_100"].as_f64().unwrap())
    };
    let (own, base) = (launch("OB_CAR"), launch("PEUGOT"));
    let f = f64::from(ob_assets::handling::launch_factors(ob_studio::engine_sounds::car_types(std::path::Path::new(&root)).iter().position(|c| c == "PEUGOT").unwrap())[0]);
    assert!((own.0 / base.0 - 0.5 / f).abs() < 1e-3 && own.1 == base.1, "{own:?} {base:?}");
}

/// With the game's own files: a typed unlock that is not an event of the career is refused (it would keep the car
/// locked for good) with the way to find a real one, and a real one is stored as the career spells it.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_unlock_that_is_not_a_career_event_is_refused_with_the_games_events() {
    let root = std::env::var("NFSU2_ROOT").unwrap();
    let (_s, dir) = fixture("cli-unlock-real", false);
    let e = car_env();
    let add = |event: &'static str| ["cars", "add", "--mod", "<mod>", "--game", &root, "--name", "OB_CAR", "--from", "PEUGOT", "--unlock", event].map(String::from);
    let go = |w: [String; 12]| {
        let w: Vec<&str> = w.iter().map(String::as_str).collect();
        run(&w, &dir, &e)
    };
    let (code, _, err) = go(add("NO_SUCH_EVENT"));
    assert_eq!(code, cli::USAGE, "{err}");
    assert!(err.contains("the career has no event NO_SUCH_EVENT") && err.contains("career show"), "{err}");
    assert!(!dir.join("cars/added.toml").exists(), "nothing written");
    let (code, _, err) = go(add("s2_circuit_3"));
    assert_eq!(code, cli::OK, "{err}");
    let file = std::fs::read_to_string(dir.join("cars/added.toml")).unwrap();
    assert!(file.contains("unlock = \"S2_CIRCUIT_3\""), "{file}");
    let (code, _, err) = run(&["cars", "unlock", "--mod", "<mod>", "--game", &root, "--name", "OB_CAR", "--event", "STAGE_0_NOPE"], &dir, &e);
    assert_eq!(code, cli::USAGE, "{err}");
}

#[test]
fn an_added_cars_own_values_are_data_rows_and_edits_go_into_the_mods_car_overlay() {
    let (_s, dir) = fixture("cli-added-car", false);
    let e = car_env();
    std::fs::create_dir_all(dir.join("cars")).unwrap();
    std::fs::write(dir.join("cars/added.toml"), "[[added]]\nname = \"OBNEW\"\ncopy_of = \"ALPHA\"\n").unwrap();
    let (code, out, err) = run(&["data", "show", "--mod", "<mod>", "--kind", "car", "--columns", "mass"], &dir, &e);
    assert!(code == cli::OK && out.contains("car:OBNEW"), "{out}{err}");
    let (code, out, err) = run(&["data", "set", "--mod", "<mod>", "--kind", "car", "--row", "car:OBNEW", "--field", "mass", "--value", "1.4"], &dir, &e);
    assert_eq!(code, cli::OK, "{out}{err}");
    let file = std::fs::read_to_string(dir.join("records/car.toml")).unwrap();
    assert!(file.contains("record = \"OBNEW\"") && file.contains("value = 1.4") && file.contains("guard = 1.25"), "{file}");
    // A car neither the game nor the mod has is still refused.
    let (code, ..) = run(&["data", "set", "--mod", "<mod>", "--kind", "car", "--row", "car:NOPE", "--field", "mass", "--value", "1.4"], &dir, &e);
    assert_ne!(code, cli::OK);
}

/// Three of the game's strings (a label, its text), as `Labels.bin` and the language file give them.
fn texts_env() -> Env {
    use ob_formats::formats::hash::bin_hash;
    let list = |l: &str, t: &str| ob_studio::strings::Original { hash: bin_hash(l), label: Some(l.into()), text: t.into() };
    let texts = vec![list("IND_ALPHA", "Press START"), list("IND_BRAVO", "Line one\nLine, \"two\""), list("IND_CHARLIE", "Back")];
    Env { texts: Box::new(move |_, _| Ok(texts.clone())), ..env() }
}

#[test]
fn the_strings_are_data_rows_whose_edits_are_steps_and_whose_tables_round_trip() {
    let (s, dir) = fixture("cli-strings", false);
    let e = texts_env();
    let set = |r: &'static str, v: &'static str| ["data", "set", "--mod", "<mod>", "--kind", "strings", "--language", "English", "--row", r, "--field", "text", "--value", v];
    let cases: &[(&str, &[&str], i32)] = &[
        ("strings-show", &["data", "show", "--mod", "<mod>", "--kind", "strings", "--language", "English"], cli::OK),
        ("strings-set-dry-run", &[&set("strings:IND_ALPHA", "Drueck START")[..], &["--dry-run"]].concat(), cli::OK),
        ("strings-set", &set("strings:IND_ALPHA", "Drueck START"), cli::OK),
        ("strings-set-unchanged", &set("strings:IND_ALPHA", "Drueck START"), cli::OK),
        ("strings-set-add", &set("strings:MY_NEW_LABEL", "Neu"), cli::OK),
        ("strings-set-unknown-hash", &set("strings:0x00000005", "x"), cli::FAILED),
        ("strings-set-read-only-column", &["data", "set", "--mod", "<mod>", "--kind", "strings", "--language", "English", "--row", "strings:IND_ALPHA", "--field", "label", "--value", "x"], cli::USAGE),
        ("strings-bad-language", &["data", "show", "--mod", "<mod>", "--kind", "strings", "--language", "Klingon"], cli::USAGE),
        ("strings-show-after", &["data", "show", "--mod", "<mod>", "--kind", "strings", "--language", "English", "--search", "neu"], cli::OK),
    ];
    for (case, words, code) in cases {
        assert_eq!(golden(case, words, &s, &dir, &e), *code, "{case}");
    }
    let file = std::fs::read_to_string(dir.join("text/english/strings.toml")).unwrap();
    assert!(file.contains("text = \"Drueck START\"") && file.contains("label = \"MY_NEW_LABEL\""), "{file}");
    // The translator's tables: CSV and PO read back what they wrote, as steps.
    let out = s.path().join("tables");
    std::fs::create_dir_all(&out).unwrap();
    for ext in ["csv", "po"] {
        let to = out.join(format!("english.{ext}"));
        let to_s = to.to_string_lossy().into_owned();
        let (code, _, err) = run(&["strings", "export", "--mod", "<mod>", "--language", "English", "--to", &to_s, "--json"], &dir, &e);
        assert_eq!(code, cli::OK, "{ext}: {err}");
        // Translate in the table: a text of the original's second string.
        let mut table = std::fs::read_to_string(&to).unwrap();
        table = if ext == "po" {
            table.replace("msgid \"Line one\\nLine, \\\"two\\\"\"\nmsgstr \"\"", "msgid \"Line one\\nLine, \\\"two\\\"\"\nmsgstr \"Zeile eins\\nZeile, \\\"zwei\\\"\"")
        } else {
            table.replace("\"Line one\nLine, \"\"two\"\"\",\n", "\"Line one\nLine, \"\"two\"\"\",\"Zeile eins\nZeile, \"\"zwei\"\"\"\n")
        };
        assert!(table.contains("Zeile eins"), "{ext}: {table}");
        std::fs::write(&to, table).unwrap();
        let (code, out_text, err) = run(&["strings", "import", "--mod", "<mod>", "--language", "English", "--from", &to_s, "--json"], &dir, &e);
        assert_eq!(code, cli::OK, "{ext}: {out_text} {err}");
        let file = std::fs::read_to_string(dir.join("text/english/strings.toml")).unwrap();
        assert!(file.contains("text = \"Zeile eins\\nZeile, \\\"zwei\\\"\""), "{ext}: {file}");
        // Importing the same table again changes nothing.
        let (code, again, _) = run(&["strings", "import", "--mod", "<mod>", "--language", "English", "--from", &to_s, "--json"], &dir, &e);
        assert_eq!(code, cli::OK);
        assert!(again.contains("unchanged"), "{ext}: {again}");
        // Undo the translation for the next format.
        let _ = std::fs::remove_file(&to);
    }
    let (_, h, _) = run(&["history", "show", "--mod", "<mod>", "--json"], &dir, &e);
    assert!(h.contains("Import 1 English strings"), "{h}");
    // The tables are not the grid's CSV.
    let (code, _, _) = run(&["data", "export", "--mod", "<mod>", "--kind", "strings", "--to", "x.csv", "--json"], &dir, &e);
    assert_eq!(code, cli::USAGE);
    // A language a mod adds.
    let adds = [
        ("strings-add-language", &["strings", "addlanguage", "--mod", "<mod>", "--name", "Klingon"][..], cli::OK),
        ("strings-add-language-again", &["strings", "addlanguage", "--mod", "<mod>", "--name", "Klingon"], cli::FAILED),
        ("strings-add-language-bad-name", &["strings", "addlanguage", "--mod", "<mod>", "--name", "9 lives"], cli::USAGE),
        ("strings-languages", &["strings", "languages", "--mod", "<mod>"], cli::OK),
    ];
    for (case, words, code) in adds {
        assert_eq!(golden(case, words, &s, &dir, &e), code, "{case}");
    }
    assert!(dir.join("text/klingon/language.toml").is_file());
    let (code, _, _) = run(&["data", "set", "--mod", "<mod>", "--kind", "strings", "--language", "klingon", "--row", "strings:IND_ALPHA", "--field", "text", "--value", "nuq", "--json"], &dir, &e);
    assert_eq!(code, cli::OK);
    assert!(std::fs::read_to_string(dir.join("text/klingon/strings.toml")).unwrap().contains("nuq"));
}

#[test]
fn the_hud_layout_commands_edit_show_and_ship_with_the_mod() {
    let (s, dir) = fixture("cli-hud", false);
    let e = env();
    assert_eq!(golden("hud-show-none", &["hud", "show", "--mod", "<mod>"], &s, &dir, &e), cli::OK);
    let set = ["hud", "set", "--mod", "<mod>", "--package", "HUD_Drag", "--object", "0x00000001"];
    assert_eq!(golden("hud-set-dry-run", &[&set[..], &["--dx", "12", "--anchor", "top-left", "--dry-run"]].concat(), &s, &dir, &e), cli::OK);
    assert!(!dir.join(ob_studio::hud::FILE).exists(), "a dry run writes nothing");
    assert_eq!(golden("hud-set", &[&set[..], &["--dx", "12", "--anchor", "top-left"]].concat(), &s, &dir, &e), cli::OK);
    assert_eq!(golden("hud-set-more", &["hud", "set", "--mod", "<mod>", "--package", "HUD_Drag.fng", "--object", "0x00000002", "--hidden", "--scale", "1.5"], &s, &dir, &e), cli::OK);
    assert_eq!(golden("hud-show", &["hud", "show", "--mod", "<mod>"], &s, &dir, &e), cli::OK);
    assert!(std::fs::read_to_string(dir.join(ob_studio::hud::FILE)).unwrap().contains("anchor = \"top-left\""));
    assert_eq!(
        golden("hud-set-bad-anchor", &[&set[..], &["--anchor", "upper"]].concat(), &s, &dir, &e),
        cli::USAGE
    );
    assert_eq!(golden("hud-set-bad-scale", &[&set[..], &["--scale", "0"]].concat(), &s, &dir, &e), cli::USAGE);
    assert_eq!(golden("hud-set-nothing", &set, &s, &dir, &e), cli::USAGE);
    assert_eq!(golden("hud-start-has-layout", &["hud", "start", "--mod", "<mod>"], &s, &dir, &e), cli::FAILED);
    // Each change is a step; the layout goes into the mod pack the mod is exported as.
    let h = History::open_read(&dir, &dir.join(store::EDITOR_DIR), ob_studio::MOD_DOCS, std::sync::Arc::new(disk::Real)).unwrap();
    assert!(h.steps().iter().filter(|st| st.label.contains("HUD")).count() >= 2);
    let packs = s.path().join("packs");
    let pto = packs.to_string_lossy().to_string();
    let (code, out, _) = run(&["modpack", "export", "--mod", "<mod>", "--to", &pto, "--json"], &dir, &e);
    assert_eq!(code, cli::OK, "{out}");
    let file = packs.join("docks-1.0.0.obpk");
    let b = ob_asset_format::bundle::Bundle::open(&file, ob_asset_format::bundle::Kind::PackFile).unwrap();
    b.verify().unwrap();
    assert!(b.get("frontend/ui/hud-layout.toml").is_some());
    // Reset takes the entry out; the last one takes the file with it.
    for o in ["0x00000001", "0x00000002"] {
        let (code, _, _) = run(&["hud", "set", "--mod", "<mod>", "--package", "HUD_Drag", "--object", o, "--reset"], &dir, &e);
        assert_eq!(code, cli::OK);
    }
    assert!(!dir.join(ob_studio::hud::FILE).exists());
    assert_eq!(golden("hud-start-no-game", &["hud", "start", "--mod", "<mod>"], &s, &dir, &no_game()), cli::NO_GAME);
}

/// `saves compare` takes any two profiles or copies, `saves fields` lists the read-only fields with their reasons,
/// and a read-only field named to `saves set` is refused with its reason.
#[test]
fn saves_compare_takes_any_two_profiles_or_copies_and_locked_fields_say_why() {
    use ob_formats::formats::native_save::{self as ns, NativeSave};
    let s = Scratch::new("cli-saves");
    let (profiles, work) = (s.0.join("profiles"), s.0.join("work"));
    for (n, cash) in [("RACER", 12_000u32), ("DRIFTER", 450_000)] {
        let mut save = NativeSave { payload: vec![0; ns::PAYLOAD_LEN] };
        save.set_name(n);
        save.set_u32(ns::CASH, cash);
        let f = profiles.join(n).join(n);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, save.to_bytes()).unwrap();
    }
    let (p, w) = (profiles.to_string_lossy().to_string(), work.to_string_lossy().to_string());
    let e = env();
    let dir = s.0.clone();
    let (code, ..) = run(&["saves", "copy", "--name", "RACER", "--profiles", &p, "--folder", &w], &dir, &e);
    assert_eq!(code, cli::OK);
    // A profile against a profile, a copy against a profile, a bare name (the copy first).
    let (code, out, _) = run(&["saves", "compare", "--name", "profile:RACER", "--with", "profile:DRIFTER", "--profiles", &p, "--folder", &w], &dir, &e);
    assert_eq!(code, cli::OK);
    assert!(out.contains("profile RACER -> profile DRIFTER") && out.contains("cash: $ 12,000 -> $ 450,000"), "{out}");
    let (_, out, _) = run(&["saves", "compare", "--name", "RACER", "--with", "DRIFTER", "--profiles", &p, "--folder", &w, "--json"], &dir, &e);
    let doc: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(doc["same"], false);
    assert_eq!(doc["diffs"][0]["field"], "cash");
    let (_, out, _) = run(&["saves", "compare", "--name", "copy:RACER", "--with", "profile:RACER", "--profiles", &p, "--folder", &w], &dir, &e);
    assert!(out.contains("no difference") && out.contains("copy RACER -> profile RACER"), "{out}");
    // A name that is neither is refused.
    let (code, _, err) = run(&["saves", "compare", "--name", "RACER", "--with", "copy:NOBODY", "--profiles", &p, "--folder", &w], &dir, &e);
    assert_eq!(code, cli::FAILED);
    assert!(err.contains("no working copy `NOBODY`"), "{err}");
    // The old ways still work.
    let (code, out, _) = run(&["saves", "compare", "--name", "RACER", "--profiles", &p, "--folder", &w], &dir, &e);
    assert_eq!(code, cli::OK);
    assert!(out.contains("copy -> profile"), "{out}");
    // Read-only fields: listed with their reasons, and refused by `saves set` with the reason.
    let (_, out, _) = run(&["saves", "fields"], &dir, &e);
    assert!(out.contains("Read only, with the reason") && out.contains("(the game's own record)") && out.contains("(not traced yet)"), "{out}");
    let (code, _, err) = run(&["saves", "set", "--name", "RACER", "--field", "visits.reached", "--value", "1", "--folder", &w], &dir, &e);
    assert_eq!(code, cli::USAGE);
    assert!(err.contains("read only (the game's own record)"), "{err}");
}

#[test]
fn roads_are_edited_and_shown_from_the_command_line() {
    let (s, dir) = fixture("cli-roads", false);
    let e = Env { assets: Box::new(|_| Box::new(GivenAssets { roads: town::town(), nets: HashMap::from([(4001, straight())]), ..Default::default() })), ..env() };
    let ok = |words: &[&str]| {
        let (code, out, err) = run(words, &dir, &e);
        assert_eq!(code, cli::OK, "{words:?}: {out}{err}");
        out
    };
    let points = "[[100,0,0],[110,50,0],[150,90,0],[200,100,0]]";
    ok(&["roads", "put", "--mod", "<mod>", "--id", "by-pass", "--points", points, "--width", "6", "--start", "1", "--end", "2", "--forward", "3", "--backward=-3"]);
    ok(&["roads", "point", "move", "--mod", "<mod>", "--road", "1", "--point", "3", "--position", "60,8,0", "--width", "5,6"]);
    ok(&["roads", "point", "add", "--mod", "<mod>", "--road", "1", "--after", "5"]);
    ok(&["roads", "split", "--mod", "<mod>", "--road", "by-pass", "--point", "2", "--id", "east"]);
    ok(&["roads", "lanes", "--mod", "<mod>", "--road", "2", "--forward", "2,5", "--backward", "[]"]);
    ok(&["roads", "join", "--mod", "<mod>", "--a", "1", "--b", "2", "--at", "200,0"]);
    assert_eq!(golden("roads-show", &["roads", "show", "--mod", "<mod>"], &s, &dir, &e), cli::OK);
    assert_eq!(golden("roads-show-one", &["roads", "show", "--mod", "<mod>", "--road", "by-pass"], &s, &dir, &e), cli::OK);
    assert_eq!(golden("roads-show-near", &["roads", "show", "--mod", "<mod>", "--near", "150,85", "--reach", "20"], &s, &dir, &e), cli::OK);
    let before = text(&dir);
    for (words, why) in [
        (&["roads", "lanes", "--mod", "<mod>", "--road", "99", "--forward", "2", "--backward", "[]"][..], "no such road"),
        (&["roads", "join", "--mod", "<mod>", "--a", "1", "--b", "2", "--at", "20,0"], "do not meet"),
        (&["roads", "separate", "--mod", "<mod>", "--road", "by-pass"], "--end"),
        (&["roads", "show", "--mod", "<mod>", "--road", "99"], "no road"),
    ] {
        let (code, out, err) = run(words, &dir, &e);
        assert_ne!(code, cli::OK, "{words:?}: {out}");
        assert!(err.contains(why), "{words:?}: {err}");
    }
    assert_eq!(text(&dir), before);
    ok(&["roads", "delete", "--mod", "<mod>", "--road", "by-pass"]);
    ok(&["roads", "reset", "--mod", "<mod>", "--road", "1"]);
    let out = ok(&["roads", "show", "--mod", "<mod>"]);
    assert!(out.contains("dead end"), "the split-off part starts nowhere now: {out}");
}

/// Two districts side by side and one place, as the game builds their records.
fn world_env() -> Env {
    use ob_assets::frontend::career::triggers::{TRIGGER_POINTS, Trigger};
    use ob_assets::frontend::career::{districts, places};
    let square = |name: &str, x: f32| {
        let mut polygon = [Vec2::ZERO; TRIGGER_POINTS];
        for (i, p) in [(x, 0.0), (x + 100.0, 0.0), (x + 100.0, 100.0), (x, 100.0)].into_iter().enumerate() {
            polygon[i] = Vec2::from(p);
        }
        let (position, gps) = (Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0));
        let hash = ob_formats::formats::hash::bin_hash(name);
        let t = Trigger { name: hash, position, gps, min: polygon[0], max: polygon[2], polygon, points: 4 };
        (t, name.to_string())
    };
    let zones: Vec<Vec<u8>> =
        [square("AIRPORT", 0.0), square("HOTELS", 100.0)].iter().map(|(t, n)| districts::original_record(t, n)).collect();
    let place = places::original_record(&square("", 0.0).0, None, "CRIB_1");
    Env {
        records: Box::new(move |_, kind| {
            Ok(match kind {
                ob_studio::records::DISTRICT => zones.clone(),
                ob_studio::records::PLACE => vec![place.clone()],
                _ => Vec::new(),
            })
        }),
        ..env()
    }
}

#[test]
fn districts_and_places_are_edited_on_the_command_line_as_in_the_world_view() {
    let (_s, dir) = fixture("cli-world", false);
    let e = world_env();
    let go = |words: &[&str]| run(&[&words[..2], &["--mod", "<mod>"], &words[2..]].concat(), &dir, &e);
    let file = |name: &str| std::fs::read_to_string(dir.join("records").join(name)).unwrap_or_default();
    let (code, out, _) = go(&["districts", "show"]);
    assert!(code == cli::OK && out.contains("AIRPORT") && out.contains("4 corners"), "{out}");
    // A dry run writes nothing.
    let grow = ["districts", "move", "--district", "airport", "--corner", "2", "--x", "160", "--y", "0"];
    let (code, out, err) = go(&[&grow[..], &["--dry-run"]].concat());
    assert!(code == cli::OK && file("district.toml").is_empty(), "{out}{err}");
    // The move, with what is worth knowing about it.
    let (code, out, err) = go(&grow);
    assert_eq!(code, cli::OK, "{out}{err}");
    assert!(out.contains("check: AIRPORT and HOTELS share about"), "{out}");
    assert!(file("district.toml").contains("p.1.x") && !file("district.toml").contains("p.1.y"), "{}", file("district.toml"));
    // The same finding in the mod's checks.
    let (_, out, _) = go(&["checks", "run"]);
    assert!(out.contains("AIRPORT and HOTELS share about") && out.contains("cannot lock the career"), "{out}");
    // A corner in, a corner out, a name.
    assert_eq!(go(&["districts", "insert", "--district", "HOTELS", "--corner", "1"]).0, cli::OK);
    let (_, out, _) = go(&["districts", "show", "--district", "HOTELS"]);
    assert!(out.contains("corner  5:") && out.contains("corner  2: 150.00, 0.00"), "{out}");
    assert_eq!(go(&["districts", "delete", "--district", "HOTELS", "--corner", "2"]).0, cli::OK);
    assert!(!file("district.toml").contains("HOTELS"), "back to the game's outline: no entry");
    assert_eq!(go(&["districts", "name", "--district", "AIRPORT", "--name", "el norte"]).0, cli::OK);
    let (_, out, _) = go(&["districts", "show"]);
    assert!(out.contains("shows EL_NORTE"), "{out}");
    // Refusals say why.
    let (code, _, err) = go(&["districts", "name", "--district", "AIRPORT", "--name", "Gotham"]);
    assert!(code == cli::FAILED && err.contains("is not one of"), "{err}");
    let (code, _, err) = go(&["districts", "name", "--district", "AIRPROT", "--name", "none"]);
    assert!(code == cli::USAGE && err.contains("Did you mean `AIRPORT`"), "{err}");
    let (code, _, err) = go(&["districts", "delete", "--district", "AIRPORT", "--corner", "0"]);
    assert!(code == cli::FAILED && err.contains("counted from 1"), "{err}");
    // One step each, and the way back.
    assert_eq!(go(&["districts", "reset", "--district", "AIRPORT"]).0, cli::OK);
    assert!(!file("district.toml").contains("AIRPORT"));
    let (_, out, _) = go(&["history", "show"]);
    assert!(out.contains("District AIRPORT: corner 2") && out.contains("District AIRPORT: name EL NORTE"), "{out}");
    // A place.
    let (code, out, err) = go(&["places", "move", "--place", "CRIB_1", "--x", "25.5", "--z", "3"]);
    assert!(code == cli::OK && out.contains("experimental: z"), "{out}{err}");
    let (_, out, _) = go(&["places", "show"]);
    assert!(out.contains("moved by 25.50, 0.00"), "{out}");
    assert_eq!(go(&["places", "move", "--place", "CRIB_1"]).0, cli::USAGE, "nothing to change");
    assert_eq!(go(&["places", "reset", "--place", "CRIB_1"]).0, cli::OK);
    assert!(!file("place.toml").contains("CRIB_1"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// With the game's own files: `world files` counts and lists a region's entries, writes one as the file a pack changes
/// it with (which reads back), and refuses an unknown entry, an unknown file and a file that exists.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn world_files_lists_a_region_and_writes_one_entry() {
    let root = std::env::var("NFSU2_ROOT").unwrap();
    let (_s, dir) = fixture("cli-world-files", false);
    let go = |w: &[&str]| run(&[&["world", "files", "--game", &root], w].concat(), &dir, &Env::system());
    let (code, out, err) = go(&["--region", "l4rd", "--json"]);
    assert_eq!(code, cli::OK, "{err}");
    assert!(out.contains("L4RD") && !out.contains("\"horizon\": 0") && !out.contains("\"horizon\":0"), "{out}");
    let (code, out, _) = go(&["--file", "horizon"]);
    assert_eq!((code, out.lines().count()), (cli::OK, 8), "{out}");
    let to = dir.join("world/L4RA/horizon.toml");
    let write = ["--file", "horizon.toml", "--item", "0", "--to", to.to_str().unwrap()];
    assert_eq!(go(&write).0, cli::OK);
    let text = std::fs::read_to_string(&to).unwrap();
    assert!(text.starts_with("schema = \"ob.horizon/1.0\"") && text.matches("[[source]]").count() == 1, "{text}");
    assert_ne!(go(&write).0, cli::OK, "never over a file");
    assert_eq!(go(&["--file", "horizon", "--item", "99"]).0, cli::USAGE);
    assert_eq!(go(&["--file", "nope"]).0, cli::USAGE);
    assert_eq!(go(&["--region", "NOPE"]).0, cli::NO_GAME);
}
