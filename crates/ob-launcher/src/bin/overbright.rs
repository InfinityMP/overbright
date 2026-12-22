//! `overbright`: the launcher (src/launcher/, docs/launcher.md).
//!
//! ```text
//! overbright [--launcher] [--screen <name>] [-- game args]
//!                                              the window; Play starts the game with the game args
//! overbright --render <screen|state> --size WxH [--scale F] out.png
//!                                              a screen (or a named state of one: no game found, a
//!                                              refused folder, …) drawn with fixed fake data into a PNG;
//!                                              `--game <folder>`: over that game's title picture
//! overbright --list-screens                    the screens, then the states
//! overbright --version          the version line and where the source is
//! overbright --list-folder <dir> [game|packages|hud]
//!                                              the folder browser's rows for that folder
//! overbright --add-packages <file|folder>…     the Mods page's "Add package…" without the window
//!                                              (a mod pack file, .obpk, is added as a mod pack)
//! overbright --add-hud-mod <file|folder>…      the Mods page's "Add HUD mod…" without the window
//! ```
//! The last three do what the window does with the same code (the
//! player's real folders) and print its lines; for scripts, the Windows
//! smoke and maintainers.
//! With "When Overbright starts: Start the game directly" (`launcher.skip`)
//! the game starts at once, unless Shift or Ctrl (or a pad's View / Back)
//! is held, `--launcher` is given, no usable game folder is saved, or the
//! last start did not finish (its marker is left: the recovery screen); a
//! failed start then opens the window on the crash screen.
//! `--support-file [folder]` writes the support file (`diag::support`). One launcher at a time. Arguments the launcher does not
//! know go to the game, as do all after `--`.

// A window program on Windows (no console window from Explorer); a start
// from a terminal attaches to it (`console::attach`).
#![cfg_attr(windows, windows_subsystem = "windows")]

use std::process::ExitCode;

use ob_launcher::launcher::{
    dirs, headless, model, run,
    screens::{Outcome, Screen},
    start_log, window,
};

/// Set for a launcher started again by "Restart now".
const RESTARTED: &str = "OB_LAUNCHER_RESTARTED";

/// Prints to stdout like the standard macro, but ends quietly when the reader has gone (`--list-screens | head`).
macro_rules! println {
    ($($t:tt)*) => { print_line(format_args!($($t)*)) };
}

fn print_line(line: std::fmt::Arguments) {
    use std::io::Write;
    if let Err(e) = writeln!(std::io::stdout(), "{line}")
        && e.kind() == std::io::ErrorKind::BrokenPipe
    {
        std::process::exit(0);
    }
}

const USAGE: &str = "usage: overbright [--launcher] [--screen <name>] [-- game args]\n       overbright --render <screen|state> --size WxH [--scale F] [--input pad|deck|ps|kbd|mouse] out.png\n       overbright --support-file [folder]\n       overbright --list-screens\n       overbright --version\n       overbright --list-folder <dir> [game|packages|hud]\n       overbright --add-packages <file|folder>…\n       overbright --add-hud-mod <file|folder>…";

/// `--list-folder`: the browser's rows (folders, then the package or
/// archive files the purpose lists), one `name<TAB>note` line each.
fn list_folder(dir: &str, kind: Option<&str>) -> Result<(), String> {
    use model::Env;
    let env = model::RealEnv;
    let dir = std::path::Path::new(dir);
    let mut rows = env.list_dirs(dir)?;
    match kind {
        None | Some("game") => {}
        Some("packages") => {
            let packages = env.list_packages(dir);
            rows.retain(|r| !packages.iter().any(|p| p.path == r.path));
            rows.extend(packages);
        }
        Some("hud") => rows.extend(env.list_archives(dir)),
        Some(k) => return Err(format!("--list-folder: {k}: game, packages or hud\n{USAGE}")),
    }
    for r in rows {
        println!("{}\t{}", r.name, r.note);
    }
    Ok(())
}

/// `--add-packages`: texture packages (TexMod, TexWizard) imported for the
/// kept game folder; a folder that is no package stands for the TexWizard
/// packs in it. A mod pack file (`.obpk`) is added as a mod pack.
fn add_packages(paths: &[String]) -> Result<(), String> {
    let (packs, paths): (Vec<_>, Vec<_>) =
        paths.iter().map(std::path::PathBuf::from).partition(|p| model::is_mod_pack_file(p));
    let mut ok = !packs.is_empty() || !paths.is_empty();
    for (added, line) in model::add_mod_packs(&model::RealEnv, &packs) {
        println!("{} {line}", if added { "ok:" } else { "error:" });
        ok &= added;
    }
    if paths.is_empty() {
        return if ok { Ok(()) } else { Err("not every package was imported".into()) };
    }
    let paths = model::expand_packages(paths);
    let root = ob_assets::qol::setup::find();
    let out = model::import_paths(&paths, root.as_deref(), &|t| eprintln!("{t}"));
    ok &= !out.is_empty();
    for o in &out {
        println!("{} {}", if o.ok { "ok:" } else { "error:" }, o.line);
        ok &= o.ok;
    }
    if ok { Ok(()) } else { Err("not every package was imported".into()) }
}

/// `--add-hud-mod`: the HUD mod's downloads converted; the result kept
/// as the HUD mod folder, as the window does.
fn add_hud_mod(paths: &[String]) -> Result<(), String> {
    let mut parts = ob_assets::hud_mod::Parts::default();
    for p in paths {
        ob_assets::hud_mod::add(&mut parts, std::path::Path::new(p));
        for n in parts.notes.drain(..) {
            println!("error: {n}");
        }
    }
    if !parts.complete() {
        if let Some(t) = ob_assets::hud_mod::waiting_line(&parts) {
            println!("info: {t}");
        }
        return Err("both parts of the HUD mod are needed".into());
    }
    let out = model::convert_hud(&parts, &|t| eprintln!("{t}"));
    let mut ok = true;
    for (mark, line) in &out.lines {
        let word = match mark {
            ob_launcher::launcher::ui::Mark::Ok => "ok:",
            ob_launcher::launcher::ui::Mark::Warn => "warning:",
            ob_launcher::launcher::ui::Mark::Info | ob_launcher::launcher::ui::Mark::Busy => "info:",
            ob_launcher::launcher::ui::Mark::Error => "error:",
        };
        ok &= *mark == ob_launcher::launcher::ui::Mark::Ok;
        println!("{word} {line}");
    }
    if let Some(dir) = &out.dir {
        ob_assets::qol::setup::save_texture_pack(Some(dir)).map_err(|e| format!("the HUD mod folder was not kept: {e}"))?;
        println!("folder: {}", dir.display());
    }
    if ok { Ok(()) } else { Err("the HUD mod was not set up".into()) }
}

/// A second start while a launcher (or the game it started) runs.
const ALREADY_RUNNING: &str = "Overbright is already running. Switch to its window, or to the game it started. To \
start it again, close that one first.";

fn main() -> ExitCode {
    ob_core::console::attach();
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `--support-file [folder]`: the support file, before any window or
    // graphics work (it must work when those fail).
    if let Some(code) = ob_menus::diag::support::cli(&args, Some(dirs::game_exe())) {
        return ExitCode::from(code);
    }
    // The launcher's log from the first line (`start_log`, docs/launcher.md
    // "When the launcher does not open"), and a panic written to it.
    let logged = start_log::window_run(&args);
    // One launcher at a time (the lock is held until the process ends);
    // taken before the log, so a second start leaves the first one's log
    // alone.
    let mut lock_error = None;
    // Started again by the launcher itself (Restart now): the one before
    // ends a moment later, its lock with it.
    let restarted = std::env::var_os(RESTARTED).is_some();
    let _lock = if logged {
        let mut tries = if restarted { 100 } else { 1 };
        let mut got = run::single_instance(&dirs::lock_file());
        while matches!(got, Ok(None)) && tries > 1 {
            tries -= 1;
            std::thread::sleep(std::time::Duration::from_millis(100));
            got = run::single_instance(&dirs::lock_file());
        }
        match got {
            Ok(Some(l)) => Some(l),
            Ok(None) => {
                ob_launcher::launcher::notice::show(ALREADY_RUNNING, false);
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                lock_error = Some(e);
                None
            }
        }
    } else {
        None
    };
    if logged {
        start_log::start(&args);
        if let Some(e) = lock_error {
            log::warn!("no launcher lock ({e}); going on");
        }
    } else {
        let _ = env_logger::Builder::from_default_env().try_init();
    }
    start_log::install_panic_hook();
    // A crash of native code (Windows: an exception the panic hook never
    // sees) written to launcher.log.
    ob_core::diag::native_crash::install(|text: &str| start_log::line(text));
    let result = std::panic::catch_unwind(|| run_cli(&args));
    let log = start_log::path();
    let told = |what: &str| if logged { start_log::failure_text(what, &log) } else { what.to_string() };
    // A window's run is told on the desktop too; a command's only where it prints.
    let tell = |msg: &str| {
        if logged { ob_launcher::launcher::notice::show(msg, true) } else { ob_core::console::fatal(msg) }
    };
    match result {
        Ok(Ok(())) => {
            start_log::finish();
            ExitCode::SUCCESS
        }
        Ok(Err(e)) => {
            start_log::line(&format!("end: the launcher stopped: {e}"));
            tell(&told(&format!("overbright: {e}")));
            ExitCode::from(2)
        }
        Err(_) => {
            let what = start_log::panic_message().unwrap_or_else(|| "(no message)".into());
            start_log::line("end: the launcher stopped after an internal error");
            tell(&told(&format!("The launcher stopped after an internal error: {what}")));
            ExitCode::from(101)
        }
    }
}

fn parse_size(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    (16..=16384).contains(&w).then_some(())?;
    (16..=16384).contains(&h).then_some((w, h))
}

fn run_cli(args: &[String]) -> Result<(), String> {
    let (ours, after) = match args.iter().position(|a| a == "--") {
        Some(i) => (&args[..i], &args[i + 1..]),
        None => (args, &[][..]),
    };
    let mut game_args: Vec<String> = Vec::new();
    let mut screen: Option<Screen> = None;
    let mut render: Option<String> = None;
    let mut size = None;
    let mut scale = 1.0f32;
    let mut out = None;
    let mut force = false;
    let mut picture_from: Option<String> = None;
    let mut input: Option<ob_launcher::launcher::platform_deck::InputKind> = None;
    let mut it = ours.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--render" => {
                let name = it
                    .next()
                    .filter(|s| Screen::parse(s).is_some() || headless::state_model(s).is_some())
                    .ok_or(format!("--render <screen|state> (--list-screens)\n{USAGE}"))?;
                render = Some(name.clone())
            }
            "--screen" => {
                screen = Some(it.next().and_then(|s| Screen::parse(s)).ok_or(format!("--screen <screen>\n{USAGE}"))?)
            }
            "--size" => size = Some(it.next().and_then(|s| parse_size(s)).ok_or(format!("--size WxH\n{USAGE}"))?),
            "--scale" => {
                scale = it
                    .next()
                    .and_then(|s| s.parse().ok())
                    .filter(|v: &f32| (0.5..=4.0).contains(v))
                    .ok_or(format!("--scale F (0.5..4)\n{USAGE}"))?
            }
            "--launcher" => force = true,
            "--input" if render.is_some() => {
                use ob_launcher::launcher::platform_deck::InputKind as K;
                input = Some(match it.next().map(String::as_str) {
                    Some("pad" | "xbox") => K::Xbox,
                    Some("deck") => K::Deck,
                    Some("ps") => K::PlayStation,
                    Some("mouse") => K::Mouse,
                    Some("kbd" | "keyboard") => K::Keyboard,
                    _ => return Err(format!("--input pad|deck|ps|kbd|mouse\n{USAGE}")),
                })
            }
            "--game" if render.is_some() => {
                picture_from = Some(it.next().ok_or(format!("--game <folder>\n{USAGE}"))?.clone())
            }
            "--version" => {
                // The about screen's two facts (the release check reads the
                // second: a published build names its source).
                println!("{}", ob_core::build_info::version_line());
                match model::source_url() {
                    Some(u) => println!("source: {u}"),
                    None => println!("{}", ob_launcher::launcher::screens::UNOFFICIAL),
                }
                return Ok(());
            }
            "--list-screens" => {
                for s in Screen::ALL {
                    println!("{}", s.name());
                }
                for (name, s) in headless::STATES {
                    println!("{name} (state of {})", s.name());
                }
                return Ok(());
            }
            "--list-folder" => {
                let dir = it.next().ok_or(format!("--list-folder <dir>\n{USAGE}"))?;
                return list_folder(dir, it.next().map(String::as_str));
            }
            #[cfg(feature = "dev-harness")]
            "--update-test" => {
                let step = it.next().ok_or(format!("--update-test <step>\n{USAGE}"))?;
                return ob_launcher::launcher::update_drive::run(step, it.next().map(String::as_str));
            }
            "--add-packages" | "--add-hud-mod" => {
                let rest: Vec<String> = it.by_ref().cloned().collect();
                if rest.is_empty() {
                    return Err(format!("{a} <file|folder>…\n{USAGE}"));
                }
                return if a == "--add-packages" { add_packages(&rest) } else { add_hud_mod(&rest) };
            }
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            x if render.is_some() && !x.starts_with("--") => out = Some(x.to_string()),
            // Anything else is the game's (design rule 6).
            x => game_args.push(x.to_string()),
        }
    }
    game_args.extend(after.iter().cloned());
    if let Some(s) = render {
        let (w, h) = size.ok_or(format!("--render needs --size WxH\n{USAGE}"))?;
        let out = out.ok_or(format!("--render needs an output file\n{USAGE}"))?;
        let fonts = ob_launcher::launcher::font::Fonts::new();
        let env = model::FakeEnv;
        let mut app =
            headless::named_app(&env, &fonts, &s, w, h, scale).ok_or(format!("{s}: no such screen or state"))?;
        if let Some(k) = input {
            app.st.input = k;
            app.rebuild(&fonts);
        }
        let picture = match &picture_from {
            Some(root) => Some(
                ob_launcher::launcher::backdrop::load(std::path::Path::new(root))
                    .ok_or(format!("{root}: no title picture found"))?,
            ),
            None => None,
        };
        let img = headless::draw_with(&app, &fonts, picture.as_ref());
        img.save(&out).map_err(|e| format!("{out}: {e}"))?;
        return Ok(());
    }
    // (One launcher at a time: `main` holds the lock.)
    // The full check of the folder found (the check screen's), so the
    // first screen says what is true; a refused folder opens on the check.
    // A kept folder that is gone is checked too: the first screen then says so (`model::first_screen`).
    let check = model::check_at_start(&model::RealEnv);
    let usable = check.as_ref().is_some_and(|c| c.usable);
    let root = check.as_ref().map(|c| c.root.clone());
    log::info!(
        "start: game folder {} ({}); game program {}",
        root.as_ref().map_or("none found".to_string(), |r| r.display().to_string()),
        match &check {
            Some(c) if c.usable => "usable",
            Some(c) if c.gone() => "not there",
            _ => "not usable",
        },
        dirs::game_exe().display()
    );
    let game =
        window::GameStart { exe: dirs::game_exe(), args: game_args, logs: true, root: root.clone().filter(|_| usable) };
    let mut failure = None;
    // When the window shows (docs/launcher.md "When the launcher
    // appears"): --launcher; Shift / Ctrl or a pad's View held; no usable
    // game folder; a start that did not finish; the skip option off.
    // Otherwise the game starts at once.
    let unfinished = usable && run::start_unfinished();
    // A finished swap of an update (the old folder removed after the new version started; docs/launcher.md "Updates").
    ob_launcher::launcher::update_check::housekeeping(unfinished);
    // Studio ended badly since the last start (a note left by a run that did not end
    // cleanly): the window shows the same report window the game's bad end gets, and the game does not
    // start under it.
    let studio_bad = if screen.is_none() && !unfinished { model::Env::studio_bad_exits(&model::RealEnv) } else { Vec::new() };
    if let Some(bad) = studio_bad.last() {
        log::info!(
            "start: {} (pid {}) ended without a clean end ({} found)",
            bad.note.program,
            bad.note.pid,
            studio_bad.len()
        );
        failure = Some(window::studio_failure(bad, None, None));
    }
    if screen.is_none() && usable && !unfinished && failure.is_none() && model::load_choices().0.skip && !force {
        if ob_launcher::launcher::platform_deck::held_at_start() {
            log::info!("Shift / Ctrl / View held: the launcher window");
        } else {
            // The Advanced page's VR switch counts for this start too (the window adds it itself at Play).
            let mut direct = game.clone();
            direct.args.extend(window::vr_args(&model::Env::prefs(&model::RealEnv)));
            match direct.start() {
                Ok(r) => {
                    let e = r.wait();
                    if !e.failed() {
                        return Ok(());
                    }
                    eprintln!("overbright: showing the failure screen ({})", e.how());
                    failure = Some(window::failure_of(&e));
                }
                Err(e) => failure = Some(model::Failure::not_started(e)),
            }
        }
    }
    let first = match (screen, &failure) {
        (Some(s), _) => s,
        (None, Some(_)) => Screen::Failure,
        (None, None) if unfinished => {
            log::info!("start: the last start did not finish");
            run::clear_start_marker();
            Screen::Recover
        }
        (None, None) => model::first_screen(check.as_ref()),
    };
    let gone = check.as_ref().is_some_and(model::CheckResult::gone);
    log::info!("start: the window, screen {}", first.name());
    let env = model::RealEnv;
    let start = window::Start { screen: first, root: root.filter(|_| usable || gone), failure, check, probe: true, game };
    match window::run_with_root(&env, start)? {
        Outcome::Restart => {
            // The same program with the same arguments, once this one ends.
            let exe = std::env::current_exe().map_err(|e| format!("restart: {e}"))?;
            log::info!("restart: starting the launcher again");
            std::process::Command::new(exe)
                .args(args)
                .env(RESTARTED, "1")
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("restart: {e}"))
        }
        Outcome::Play | Outcome::Quit | Outcome::Stay => Ok(()),
    }
}
