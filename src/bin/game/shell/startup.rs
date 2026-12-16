//! The process's start: the allocator, glibc's malloc tuning, the crash
//! hook, the headless modes' data folders, then the command line.
use crate::*;
use super::command::{Command, TempData};

/// The game's allocator (`nfsu2::allocator`): mimalloc fast or lean, or
/// the system allocator, picked by the machine or NFSU2_ALLOC at the first
/// allocation. Without the default `mimalloc` feature, the system's.
#[cfg(feature = "mimalloc")]
#[global_allocator]
static ALLOCATOR: nfsu2::allocator::GameAlloc = nfsu2::allocator::GameAlloc;

/// glibc's malloc with transparent huge pages (`glibc.malloc.hugetlb=1`):
/// its heaps then grow in 2 MB steps backed by huge pages, where 4 KB
/// steps and faults stalled the loaders' threads (a rival's car load
/// ~450–580 ms instead of ~10–20; a race load 630–860 ms against 270–440,
/// at +15–20 MB peak; mimalloc: 470–550 ms at +425 MB). A tunable is read
/// only at the process's start, so the game starts itself again once with
/// it set (unless GLIBC_TUNABLES already names it, or NFSU2_NO_MALLOC_THP
/// is set). Nothing else changes; without THP (`never`) glibc ignores it.
/// Kept with mimalloc too, where glibc serves only the C libraries
/// (Vulkan driver, audio): race loads there 513–538 against 544–832 ms
/// and process CPU −0.1 ms a frame, peak ±30 MB (2026-10-31, noisy), for
/// one exec at start; for the system mode (small machines) it is the
/// measured fast path.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn malloc_with_huge_pages() {
    use std::os::unix::process::CommandExt;
    const TUNABLE: &str = "glibc.malloc.hugetlb";
    let current = std::env::var("GLIBC_TUNABLES").unwrap_or_default();
    if current.contains(TUNABLE) || debug_env().no_malloc_thp {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let mut args = std::env::args_os();
    let arg0 = args.next().unwrap_or_else(|| exe.clone().into_os_string());
    let tunables = if current.is_empty() { format!("{TUNABLE}=1") } else { format!("{current}:{TUNABLE}=1") };
    // exec returns only on failure: then the game runs on as it is.
    let _ = std::process::Command::new(&exe).arg0(arg0).args(args).env("GLIBC_TUNABLES", tunables).exec();
}

/// How long the window's exit waits for the cache writes in flight.
const EXIT_FLUSH: std::time::Duration = std::time::Duration::from_millis(1000);

pub(crate) fn main() -> Result<()> {
    // This thread runs the simulation's ticks: the floating-point control state is the default from here on and
    // nothing changes it again (`ob_core::float_env`).
    ob_core::float_env::set_default();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    malloc_with_huge_pages();
    // The start's clock for the log's waits (`qol::waits`).
    ob_settings::qol::waits::started();
    // The loaders parse on many threads; glibc would give each its own
    // malloc arena, and the parsed data freed later leaves them
    // fragmented (hundreds of MB over a long session). A few arenas do.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn mallopt(param: i32, value: i32) -> i32;
        }
        const M_ARENA_MAX: i32 = -8;
        // SAFETY: a plain glibc call, before any thread is started.
        unsafe { mallopt(M_ARENA_MAX, 4) };
    }
    // A portable install keeps the driver's shader caches in its data
    // folder too (`platform::dirs::driver_cache_vars`; nothing otherwise).
    let portable = ob_core::platform::dirs::portable_base();
    for (name, dir) in ob_core::platform::dirs::driver_cache_vars(
        ob_core::platform::dirs::Os::CURRENT,
        &|n: &str| std::env::var_os(n),
        portable.as_deref(),
    ) {
        // SAFETY: set before any thread is started.
        unsafe { std::env::set_var(name, dir) };
    }
    // Windows GUI build: the starting terminal's console, if any.
    ob_core::console::attach();
    // env_logger as before, with the crash report's log ring and panic
    // hook (QoL, clone deviation: reports are written only when the
    // Enhancements page's Crash Reports is on).
    ob_settings::qol::crash::install();
    #[cfg(feature = "mimalloc")]
    log::info!("allocator: {}", nfsu2::allocator::describe());
    // An allocation that fails leaves the memory figures and the screen
    // in the error output, the log and the crash report (`shell::oom`).
    #[cfg(feature = "mimalloc")]
    nfsu2::allocator::on_allocation_failure(super::oom::allocation_failed);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `--vr` (docs/playing/vr.md, opt-in): the device made through OpenXR for a headset (`ob_render::render::xr`); taken
    // out before the other flags are read. In a build without the `vr` feature: a line, and the flat game.
    // `--vr-dump-frames <dir>`: the eye pairs saved as PNG (a check aid, with `--vr`).
    if let Some(i) = args.iter().position(|a| a == "--vr-dump-frames") {
        args.remove(i);
        let dir = args.get(i).is_some_and(|a| !a.starts_with("--")).then(|| args.remove(i));
        #[cfg(feature = "vr")]
        match dir {
            Some(d) => ob_render::render::xr::set_dump_dir(d.into()),
            None => log::warn!("--vr-dump-frames needs a folder"),
        }
        #[cfg(not(feature = "vr"))]
        let _ = dir;
    }
    if let Some(i) = args.iter().position(|a| a == "--vr") {
        args.remove(i);
        #[cfg(feature = "vr")]
        ob_render::render::xr::request();
        #[cfg(not(feature = "vr"))]
        log::warn!("--vr: this build has no VR support (build with `--features vr`); the flat game");
    }
    let command = Command::parse(&args);
    // The modding tools are reachable only with `--editor` (docs/modding/map-editor.md).
    ob_assets::tools::map::set_editor_enabled(args.iter().any(|a| a == "--editor"));
    if command == Command::Version {
        println!("{}", ob_core::build_info::version_line());
        return Ok(());
    }
    if command == Command::Help {
        println!("{}", dev_hooks::USAGE);
        return Ok(());
    }
    // `--probe`: the launcher's hardware check (no window, no game files;
    // `shell::probe`).
    if command == Command::Probe {
        std::process::exit(super::probe::run());
    }
    // `--support-file [folder]`: the support file, no window (also when
    // the game cannot open one; docs/troubleshooting.md).
    if command == Command::SupportFile {
        std::process::exit(i32::from(ob_menus::diag::support::cli(&args, None).unwrap_or(1)));
    }
    // `--list-adapters`: the adapters, for the support file.
    if command == Command::ListAdapters {
        for l in ob_menus::diag::support::adapter_lines() {
            println!("{l}");
        }
        return Ok(());
    }
    // A flag the game does not know (the developer harness's, in a build
    // without it): the usage, exit code 2.
    if let Command::Unknown(flag) = &command {
        eprintln!("game: unknown option {flag}\n{}", dev_hooks::USAGE);
        std::process::exit(2);
    }
    // `--language <name>`: this run's text language (a usage error when
    // malformed); `first_run::game_folder` checks it against the game folder.
    match super::cli::language_arg(&args) {
        Ok(Some(l)) => {
            let _ = super::cli::LANGUAGE_ARG.set(l);
        }
        Ok(None) => {}
        Err(e) => {
            eprintln!("game: {e}\n{}", dev_hooks::USAGE);
            std::process::exit(2);
        }
    }
    // The desktop map editor's test run (`cli::MapTest`): only its mod for
    // this run; a malformed one is a usage error.
    match super::cli::MapTest::parse(&args) {
        Ok(Some(t)) if matches!(command, Command::Window { .. }) => {
            use ob_assets::tools::map::Only;
            let only = match &t.file {
                Some(path) => {
                    if let Err(e) = ob_map::tools::map::store::read_file(path) {
                        eprintln!("game: --map-file: {e:#}");
                        std::process::exit(2);
                    }
                    Only::File { folder: t.folder.clone(), path: path.clone() }
                }
                None => Only::Folder(t.folder.clone()),
            };
            ob_assets::tools::map::set_only(Some(only));
            // Studio's link: worlds keep their original placements for live edits.
            ob_assets::tools::map::set_live(t.link.is_some());
            // Studio's link: the mod's own car, part, preset and engine table values count for this run (and are read
            // again when they change, `flow::live_apply`). Other runs read the mounted packs' only.
            if t.link.is_some() {
                let root = match &t.file {
                    Some(path) => ob_map::tools::map::store::root_of_file(path),
                    None => ob_map::tools::map::store::maps_dir().join(&t.folder),
                };
                ob_assets::mod_packs::set_test_mod(Some((t.folder.clone(), root)));
            }
            // Studio Looks: the mod's textures live in this run (opt-in).
            if let Some(dir) = &t.looks {
                ob_render::render::pack_reload::set_live(Some(dir.clone()));
                log::info!("map test: live textures from {}", dir.display());
            }
            log::info!("map test: mod {} ({})", t.folder, t.race.as_deref().map_or("free roam", |r| r));
            let _ = super::cli::MAP_TEST.set(t);
        }
        Ok(_) => {}
        Err(e) => {
            eprintln!("game: {e}\n{}", dev_hooks::USAGE);
            std::process::exit(2);
        }
    }
    // `--dev-harness`: this build has the developer harness (the checks
    // ask before they test a binary; a shipping build answers with the
    // usage error above).
    #[cfg(feature = "dev-harness")]
    if command == Command::DevHarness {
        println!("dev-harness: on");
        return Ok(());
    }
    // `--shot-list`: every `--shot` target of the check set, `name<TAB>group`
    // (the shot table; scripts/checks/shot_targets.py).
    #[cfg(feature = "dev-harness")]
    if command == Command::ShotList {
        dev_hooks::print_shot_list();
        return Ok(());
    }
    // First run: the game folder (QoL; nothing changes when NFSU2_ROOT
    // names a complete install).
    match game_folder(&command) {
        Ok(true) => {}
        Ok(false) => return Ok(()),
        Err(e) => {
            // The launcher's failure screen reads the kind (`launch::error::ErrorKind`).
            eprintln!("{}", ob_menus::launch::error::ErrorKind::GameFiles.line());
            log::error!("no usable game folder: {e:#}");
            ob_core::log_file::flush(std::time::Duration::from_millis(300));
            ob_core::console::fatal(&e.to_string());
            std::process::exit(2);
        }
    }
    // Several seeded playthroughs, each a child process of its own.
    #[cfg(feature = "dev-harness")]
    if let Command::PlaythroughAll(seeds) = &command {
        return playthrough::playthrough_all(seeds.as_deref());
    }
    // The headless modes' data folders (removed at the end).
    let _data = headless_data(&command);
    // The asset layer (src/asset_layer.rs): the imported base set when there is one and it verifies, else the
    // game folder as before; `NFSU2_BASE=off` keeps the game folder.
    ob_assets::asset_layer::mount_from_env(&ob_core::game_root());
    // --crash-test: a deliberate panic with Crash Reports on (in the data
    // folder's overbright/crashes), to check the report.
    // `--crash-test oom`: an allocation that fails instead (the
    // out-of-memory line, log and report of `shell::oom`), then the end
    // the standard library gives such a failure.
    if command == Command::CrashTest {
        ob_settings::qol::Enhancements { crash_reports: true, ..Default::default() }.apply();
        #[cfg(feature = "mimalloc")]
        if args.get(1).is_some_and(|a| a == "oom") {
            log::warn!("crash test: a log line before the failed allocation");
            ob_core::diag::events::record(ob_core::diag::events::Kind::Screen, "crash test".to_string());
            let layout = std::alloc::Layout::from_size_align(1 << 62, 4096).expect("the test's layout");
            // SAFETY: a non-zero layout; the block is never used (it cannot
            // be had: 4 EiB).
            let p = unsafe { std::alloc::alloc(layout) };
            if p.is_null() {
                std::alloc::handle_alloc_error(layout);
            }
        }
        log::warn!("crash test: a log line before the panic");
        panic!("crash test");
    }
    if let Command::VerifyCache(names) = &command {
        return verify_cache(names);
    }
    if matches!(command, Command::Window { .. }) {
        start_diagnostics(&args);
    }
    let result = run(&command, &args);
    // A first run's cache files are finished before the process ends; the
    // window's exit waits at most `EXIT_FLUSH` for them (docs/original/exit.md: the
    // shipping game took 20-30 s to end on a busy disk; what is left is
    // made again on the next start). The original's quit saves nothing
    // (WM_CLOSE 0x5CCE6C sets 0x864F48, the loop 0x5811D0 ends,
    // 0x5CF970 tears down, exit(0)): docs/original/exit.md.
    if matches!(command, Command::Window { .. }) {
        let left = ob_core::cache::flush_within(Some(EXIT_FLUSH));
        if left > 0 {
            log::info!("exit: {left} cache write(s) left for the next start");
        }
    } else {
        ob_core::cache::flush();
    }
    ob_assets::asset_layer::report();
    if let Err(e) = &result {
        // In the log file too (a player's report then has the reason).
        log::error!("the game stopped: {e:#}");
        ob_core::diag::events::record(ob_core::diag::events::Kind::Error, format!("the game stopped: {e:#}"));
        ob_core::log_file::flush(std::time::Duration::from_millis(300));
        ob_core::console::show_if_unseen(&format!("{e:#}"));
    }
    result
}

/// The window run's diagnostics (docs/troubleshooting.md): the first line
/// of the log names the start, the event ring's clock starts, a crash that
/// is no panic (Windows) is written to the log, and the watchdog watches
/// for hangs. Reads clocks and counters only.
fn start_diagnostics(args: &[String]) {
    use ob_core::diag::{events, native_crash};
    events::start();
    let portable = ob_core::platform::dirs::portable_base().is_some();
    let line = format!(
        "start: {}; arguments {args:?}; portable {}; Overbright's folder {}",
        ob_core::build_info::version_line(),
        if portable { "yes" } else { "no" },
        ob_core::platform::dirs::app().display()
    );
    ob_core::log_file::fact(&line);
    events::record(events::Kind::Start, line);
    // The crash line names the shader module or pipeline the crashing
    // thread was making (a driver that crashes while it compiles).
    native_crash::set_context(ob_render::render::core::device_cache::making_here);
    native_crash::install(|line| {
        ob_core::log_file::send(format!("[ERROR crash] {line}"));
        events::record(events::Kind::Error, line.to_string());
        ob_core::log_file::send(format!(
            "[WARN events] the last events (a native crash):\n{}",
            ob_core::log_file::scrub(&events::text())
        ));
        ob_core::log_file::flush(std::time::Duration::from_millis(500));
    });
    events::watchdog();
}

/// The data folder a headless mode works in (`XDG_DATA_HOME`), before any
/// thread is started; the one it made for itself is removed when the
/// returned guard drops.
#[cfg_attr(not(feature = "dev-harness"), allow(unused_variables))]
fn headless_data(command: &Command) -> TempData {
    #[cfg_attr(not(feature = "dev-harness"), allow(unused_mut))]
    let mut made = TempData(None);
    // The self-test keeps its profile and options in a directory of its
    // own, so runs side by side don't share (and overwrite) one save.
    // Screenshots likewise: a shot may start careers, play and save, and
    // must never touch the player's own save or options.
    #[cfg(feature = "dev-harness")]
    if matches!(command, Command::Shot(_)) && !debug_env().shot_real_save {
        // NFSU2_SHOT_DATA=<dir>: a prepared folder instead (e.g. a copy
        // holding a profile, for the Profile Manager's lists).
        let given = debug_env().shot_data.clone();
        let dir = given
            .clone()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join(format!("nfsu2-shot-{}", ob_core::unique_tag())));
        if given.is_none() {
            made.0 = Some(dir.clone());
        }
        // SAFETY: set before any thread is started.
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        ob_core::platform::dirs::ignore_portable();
    }
    // The flows too: a folder of their own unless NFSU2_FLOW_DATA names
    // one (a copy of the profiles to replay); never the player's own.
    #[cfg(feature = "dev-harness")]
    if *command == Command::Playthrough {
        let dir = std::env::temp_dir().join(format!("nfsu2-playthrough-{}", ob_core::unique_tag()));
        let _ = std::fs::remove_dir_all(&dir);
        made.0 = Some(dir.clone());
        // SAFETY: set before any thread is started.
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        ob_core::platform::dirs::ignore_portable();
    }
    #[cfg(feature = "dev-harness")]
    if matches!(command, Command::Flow(_)) {
        let given = debug_env().flow_data.clone();
        let dir = given
            .clone()
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join(format!("nfsu2-flow-{}", ob_core::unique_tag())));
        if given.is_none() {
            made.0 = Some(dir.clone());
        }
        // SAFETY: set before any thread is started.
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        ob_core::platform::dirs::ignore_portable();
    }
    #[cfg(feature = "dev-harness")]
    if matches!(command, Command::Selftest | Command::SelftestShowcase | Command::Bench(..) | Command::Photo(..)) {
        // A bench may take `--flow`'s NFSU2_FLOW_DATA (a copy of a save to
        // load with NFSU2_FLOW_LOAD).
        let flow_data = matches!(command, Command::Bench(..))
            .then(|| debug_env().flow_data.clone())
            .flatten();
        let given = flow_data.is_some();
        let dir = flow_data
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join(format!("nfsu2-selftest-{}", ob_core::unique_tag())));
        if !given {
            made.0 = Some(dir.clone());
        }
        // SAFETY: set before any thread is started.
        unsafe { std::env::set_var("XDG_DATA_HOME", &dir) };
        ob_core::platform::dirs::ignore_portable();
    }
    made
}
