//! The garage in the body shop keeps its memory and GPU objects bounded
//! while it is shown and while parts change (report #678: the game's
//! memory grew by about 100 MB a second in the body and graphics shops on
//! a Windows machine until it ran out). This does not reproduce that
//! growth (it was not seen on Linux offscreen); it pins what was ruled out:
//! the shop's own scene, a part list's close view and part changes built on
//! threads, with the reporter's Enhancements and sound on.
use super::*;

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
    super::test_isolation::exclusive();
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
    let (rss0, live0) = (rss_mb(), live(&game));
    // Shown for a while, then a buy after another (every part listed).
    frames(&mut game, 300);
    let first = built(&game);
    for &(slot, hash) in parts.iter().take(24) {
        game.profile.as_mut().unwrap().installed.insert(slot, hash);
        frames(&mut game, 20);
    }
    frames(&mut game, 120);
    assert_ne!(built(&game), first, "the part changes built other cars");
    let (rss1, live1) = (rss_mb(), live(&game));
    eprintln!("resident {rss0} -> {rss1} MB; {live0:?} -> {live1:?}");
    for ((name, a), (_, b)) in live0.iter().zip(&live1) {
        // The shown car and up to GARAGE_READY + GARAGE_PREFETCH others are
        // kept; each holds a few dozen objects of a kind at most.
        assert!(*b <= a + 120, "{name}: {a} -> {b}");
    }
    assert!(rss1 < rss0 + 400, "resident memory {rss0} -> {rss1} MB");
}
