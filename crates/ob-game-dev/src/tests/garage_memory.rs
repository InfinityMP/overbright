//! The garage in the body shop keeps its memory and GPU objects bounded
//! while it is shown and while parts change (report #678: the game's
//! memory grew by about 100 MB a second in the body and graphics shops on
//! a Windows machine until it ran out). This does not reproduce that
//! growth (it was not seen on Linux offscreen); it pins what was ruled out:
//! the shop's own scene, a part list's close view and part changes built on
//! threads, with the reporter's Enhancements and sound on.
//!
//! Both tests measure the process's memory, so each runs in a process of its
//! own ([`alone`]): in the test binary's process every other test that runs
//! at the same time (the ones without a `Game` are not held off by
//! `test_isolation::exclusive`), the threads earlier tests left running and
//! the memory the allocator keeps from them all counted too (a gate under
//! load: +423 MB where the garage itself held its bytes flat).
use super::*;

/// Set in the process [`alone`] starts: the test measures there.
const ALONE: &str = "OB_TEST_MEMORY_ALONE";

/// Whether the calling test measures in this process: true in the process
/// of its own [`alone`] started for it (the test binary run again with only
/// this test, the game's allocation count on). Otherwise starts that process
/// (in this test's memory slot), shows its output, checks it passed and
/// returns false.
fn alone(test: &str) -> bool {
    if std::env::var_os(ALONE).is_some() {
        return true;
    }
    // The other process's game takes this test's memory slot.
    ob_game::test_isolation::slot();
    let name = format!("{}::{test}", module_path!().split_once("::").map_or(module_path!(), |m| m.1));
    // Its sandbox inside this process's (`Game::new`'s data folder).
    let tmp = std::env::temp_dir().join(format!("nfsu2-unittest-{}", std::process::id())).join(test);
    std::fs::create_dir_all(&tmp).unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &name, "--nocapture", "--test-threads=1"])
        .env(ALONE, "1")
        .env("NFSU2_ALLOC_COUNT", "1")
        .env("TMPDIR", &tmp)
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    eprintln!("{text}");
    assert!(out.status.success(), "{name} in a process of its own failed (output above)");
    assert!(text.contains("test result: ok. 1 passed"), "{name} did not run in its own process (output above)");
    false
}

/// The bytes the game holds (MB; the allocator's count, without what the
/// allocator keeps for reuse).
fn held_mb() -> i64 {
    crate::allocator::counting::live().expect("the allocation count (NFSU2_ALLOC_COUNT=1)") >> 20
}

/// The #678 reporter's Enhancements (their support file's options.txt).
const REPORTER: &str = "enh.post_aa 2
enh.aa_msaa 8
enh.aa_filter 3
enh.sharpen 75
enh.road_reflection 1
enh.car_reflection 256
enh.detail_distance 150
enh.car_detail 200
enh.enhanced_reflections 1
enh.hdr_gamma 1
enh.fix_models 1
enh.dynamic_lamps 1
enh.ambient_detail 1
enh.headlight_beams 1";

/// The process's resident memory (MB; Linux).
fn rss_mb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find(|l| l.starts_with("VmRSS:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
        / 1024
}

/// The GPU objects the game holds now, by kind (after the device is idle).
fn live(game: &Game) -> Vec<(&'static str, usize)> {
    let gpu = &game.platform.window.as_ref().unwrap().gpu;
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    let h = gpu.instance.generate_report().expect("a wgpu-core instance").hub;
    vec![
        ("bind groups", h.bind_groups.num_kept_from_user),
        ("buffers", h.buffers.num_kept_from_user),
        ("textures", h.textures.num_kept_from_user),
        ("texture views", h.texture_views.num_kept_from_user),
        ("render pipelines", h.render_pipelines.num_kept_from_user),
        ("query sets", h.query_sets.num_kept_from_user),
        ("samplers", h.samplers.num_kept_from_user),
    ]
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_body_shop_garage_keeps_its_memory_bounded() {
    if !alone("the_body_shop_garage_keeps_its_memory_bounded") {
        return;
    }
    ob_game::test_isolation::exclusive();
    let mut game = Game::new().unwrap();
    let mut p = Profile::new("GARAGE_MEMORY");
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(p);
    super::tick_effects::offscreen_window(&mut game, 640, 360);
    for line in REPORTER.lines() {
        if let Some((k, v)) = line.split_once(' ') {
            game.settings.enh.parse(k, v);
        }
    }
    game.settings.apply_enhancements();
    // Sound as the window's game has it, rendered silently at real time.
    let mixer = ob_audio::audio::mixer::Mixer::offline(48_000);
    mixer.spawn_realtime(480, |_| {});
    game.audio = Some(game.new_audio(mixer));
    // The body shop (kind 2) and its parts browser in a part list.
    let shop = game.game_data.career.shops.iter().position(|s| s.kind == 2).expect("a body shop");
    game.shop.visit = Some(game.game_data.career.shops[shop].hash);
    game.mode = game.parts_browser(0, None);
    let parts: Vec<(u8, u32)> = match &mut game.mode {
        Mode::Menu(Menu::Parts(b)) => {
            b.category = b.categories.iter().position(|c| c.slot != 0xFF && c.parts.len() > 1).unwrap();
            b.part = Some(0);
            b.categories
                .iter()
                .filter(|c| c.slot != 0xFF)
                .flat_map(|c| c.parts.iter().map(move |p| (c.slot, p.0)))
                .collect()
        }
        _ => panic!("the parts browser"),
    };
    let frames = |game: &mut Game, n: usize| {
        for _ in 0..n {
            let a = game.advance(1.0 / 60.0).unwrap();
            game.draw_at(a).unwrap();
        }
    };
    let built = |game: &Game| game.render.garage.as_ref().and_then(|g| g.car.as_ref().map(|c| c.1.clone()));
    // Settled: the scene, its car, the cars built ahead and the pipelines.
    frames(&mut game, 300);
    let (rss0, held0, live0) = (rss_mb(), held_mb(), live(&game));
    // Shown for a while, then a buy after another (every part listed).
    frames(&mut game, 300);
    let first = built(&game);
    for &(slot, hash) in parts.iter().take(24) {
        game.profile.as_mut().unwrap().installed.insert(slot, hash);
        frames(&mut game, 20);
    }
    frames(&mut game, 120);
    assert_ne!(built(&game), first, "the part changes built other cars");
    let (rss1, held1, live1) = (rss_mb(), held_mb(), live(&game));
    eprintln!("resident {rss0} -> {rss1} MB; held {held0} -> {held1} MB; {live0:?} -> {live1:?}");
    for ((name, a), (_, b)) in live0.iter().zip(&live1) {
        // The shown car and up to GARAGE_READY + GARAGE_PREFETCH others are
        // kept; each holds a few dozen objects of a kind at most.
        assert!(*b <= a + 120, "{name}: {a} -> {b}");
    }
    // The bytes the game holds: the shown car and the kept ones replaced,
    // not added (flat when measured: 379 -> 378 MB).
    assert!(held1 < held0 + 128, "held memory {held0} -> {held1} MB");
    assert!(rss1 < rss0 + 400, "resident memory {rss0} -> {rss1} MB");
}

/// The process's anonymous resident memory (MB; Linux): the heaps, without
/// the mapped files.
fn anon_mb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    s.lines()
        .find(|l| l.starts_with("RssAnon:"))
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0)
        / 1024
}

/// The GPU memory the game's allocations hold (MB, wgpu's allocator report).
fn gpu_mb(game: &Game) -> u64 {
    let gpu = &game.platform.window.as_ref().unwrap().gpu;
    gpu.device.generate_allocator_report().map_or(0, |r| r.total_allocated_bytes) >> 20
}

/// A minute in the shops as a player spends it (report #678: the Windows
/// build's memory grew with every part or colour looked at until Windows
/// refused more): the body shop's part list shown, stepped through (each
/// previewed car built on a thread), parts bought, the paint shop's colours
/// stepped through and the doors' decals shown, at 60 frames a second;
/// then the stepping again at 144. After the first steps (the cars kept
/// around the shown one built, the pipelines made) the process's heap and
/// the GPU memory stay flat, at either rate. The #678 growth itself was the
/// Windows build's allocator keeping each ended thread's memory
/// (`crate::allocator`, the thread end): Linux never had it, the Windows
/// build under Wine shows it with `--bench shops` (the `steps` screen).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_minute_in_the_shops_keeps_memory_flat() {
    if !alone("a_minute_in_the_shops_keeps_memory_flat") {
        return;
    }
    ob_game::test_isolation::exclusive();
    let mut game = Game::new().unwrap();
    let mut p = Profile::new("SHOP_MINUTE");
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    p.cash = 9_000_000;
    game.profile = Some(p);
    super::tick_effects::offscreen_window(&mut game, 640, 360);
    for line in REPORTER.lines() {
        if let Some((k, v)) = line.split_once(' ') {
            game.settings.enh.parse(k, v);
        }
    }
    game.settings.apply_enhancements();
    let shop_of = |g: &Game, kind: u8| g.game_data.career.shops.iter().find(|s| s.kind == kind).map(|s| s.hash);
    // `secs` seconds at `fps`, `keys` (each a menu key) spread over each
    // second; the changes of the car shown counted. Each key waits (in real
    // time) for the car its preview builds on a thread, as a player's pace
    // would give it.
    let shown = std::cell::RefCell::new((String::new(), 0usize));
    let run = |game: &mut Game, secs: usize, fps: usize, keys: &dyn Fn(usize) -> Vec<Key>| {
        for s in 0..secs {
            let k = keys(s);
            for f in 0..fps {
                if !k.is_empty() && f % (fps / k.len()) == 0 && f / (fps / k.len()) < k.len() {
                    game.menu_key(k[f / (fps / k.len())]).unwrap();
                    for _ in 0..200 {
                        if game.render.garage.as_ref().is_none_or(|g| g.car_job.is_none()) {
                            break;
                        }
                        let a = game.advance(1.0 / fps as f32).unwrap();
                        game.draw_at(a).unwrap();
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                }
                let a = game.advance(1.0 / fps as f32).unwrap();
                game.draw_at(a).unwrap();
                if let Some(c) = game.render.garage.as_ref().and_then(|g| g.car.as_ref()) {
                    let now = format!("{} {:?}", c.0, c.1);
                    let mut s = shown.borrow_mut();
                    if s.0 != now {
                        *s = (now, s.1 + 1);
                    }
                }
            }
        }
    };
    let step = |s: usize| if (s / 2) % 2 == 0 { Key::Down } else { Key::Up };
    // The body shop's part list.
    game.shop.visit = shop_of(&game, 2);
    game.mode = game.parts_browser(0, None);
    if let Mode::Menu(Menu::Parts(b)) = &mut game.mode {
        b.category = b.categories.iter().position(|c| c.slot != 0xFF && c.parts.len() > 1).unwrap();
    }
    game.menu_key(Key::Accept).unwrap();
    run(&mut game, 6, 60, &|_| vec![]);
    // Stepped through, two part changes a second.
    run(&mut game, 4, 60, &|s| vec![step(s); 2]);
    let (anon0, gpu0) = (anon_mb(), gpu_mb(&game));
    run(&mut game, 16, 60, &|s| vec![step(s + 4); 2]);
    // Bought: a step, the part's question and its Yes.
    run(&mut game, 10, 60, &|s| vec![step(s), Key::Accept, Key::Accept]);
    let (anon1, gpu1) = (anon_mb(), gpu_mb(&game));
    // The paint shop's colours, a step a second.
    game.menu_key(Key::Back).unwrap();
    game.shop.visit = shop_of(&game, 1);
    game.mode = game.paint_shop(0, None, None);
    game.menu_key(Key::Accept).unwrap();
    run(&mut game, 12, 60, &|s| vec![step(s)]);
    // The doors' decals.
    game.shop.decal_node = 0x10001;
    game.mode = game.decal_shop(0x10001, 1, Some(1));
    run(&mut game, 12, 60, &|_| vec![]);
    let (anon2, gpu2) = (anon_mb(), gpu_mb(&game));
    // The part list stepped through again at 144 frames a second.
    game.shop.visit = shop_of(&game, 2);
    game.mode = game.parts_browser(0, None);
    if let Mode::Menu(Menu::Parts(b)) = &mut game.mode {
        b.category = b.categories.iter().position(|c| c.slot != 0xFF && c.parts.len() > 1).unwrap();
    }
    game.menu_key(Key::Accept).unwrap();
    run(&mut game, 12, 144, &|s| vec![step(s); 2]);
    let (anon3, gpu3) = (anon_mb(), gpu_mb(&game));
    let cars = shown.borrow().1;
    eprintln!(
        "heap {anon0} -> {anon1} -> {anon2} -> {anon3} MB; GPU {gpu0} -> {gpu1} -> {gpu2} -> {gpu3} MB; the car shown changed {cars} times"
    );
    assert!(cars >= 60, "the car shown changed {cars} times");
    // ~70 previews and 10 buys after the baseline: a leak of even 2 MB a
    // preview passes these bounds; the #678 one was ~30 MB.
    for (when, anon, gpu) in
        [("after the buys", anon1, gpu1), ("after the paint shop", anon2, gpu2), ("at 144 fps", anon3, gpu3)]
    {
        assert!(anon <= anon0 + 220, "the heap grew {anon0} -> {anon} MB {when}");
        assert!(gpu <= gpu0 + 96, "the GPU memory grew {gpu0} -> {gpu} MB {when}");
    }
}
