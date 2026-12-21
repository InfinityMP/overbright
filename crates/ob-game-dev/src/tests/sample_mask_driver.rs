//! Issue #682 (and #155): AMD's own Vulkan driver (amdvlk64.dll, LLPC)
//! crashes building a pipeline whose fragment shader writes
//! `@builtin(sample_mask)` as naga wrote it then, a scalar, which is invalid
//! Vulkan SPIR-V (third_party/naga writes the array now, #865; untried on
//! AMD's driver, which is still given none). The reporter's setup: native
//! Anti-Aliasing at 2x (custom 14 = 1) with LOD Fade on; changing an Enhancements option made the game
//! build LOD Fade's MSAA forms (`fs_*_fade_ms`, world and car) and the
//! driver crashed in two threads at once. On such a driver the renderer
//! builds no sample-mask form (`backend::sample_mask_writes_ok`): every
//! Enhancements row changed through the options screen, with the drive
//! drawn before and after, makes LOD Fade's forms but none that writes the
//! mask. The control on this machine's driver (which takes them) shows the
//! same flow does build them there, so the check would see a regression.
use super::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// The reporter's rows: native AA 2x (custom 14) and LOD Fade.
fn reporter_setup(game: &mut Game) {
    game.settings.custom[14] = 1;
    assert!(game.settings.enh.parse("enh.lod_fade", "1"));
    game.settings.apply_enhancements();
}

fn frames(game: &mut Game, n: usize) {
    for _ in 0..n {
        game.step_for(1.0 / 60.0).unwrap();
        game.draw().unwrap();
    }
}

/// The flow; returns the (LOD Fade forms, sample-mask forms) made in it.
fn flow(avoid: bool) -> (u64, u64) {
    let mut game = Game::new().unwrap();
    let mut p = Profile::new("SAMPLE_MASK_TEST");
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(p);
    super::tick_effects::offscreen_window(&mut game, 640, 360);
    // As the device answers for AMD's own Vulkan driver
    // (`backend::sample_mask_writes`, asked where each pipeline is made).
    if avoid {
        // SAFETY: the game tests run one at a time (`test_isolation`).
        unsafe { std::env::set_var("NFSU2_SAMPLE_MASK", "0") };
    }
    reporter_setup(&mut game);
    let built = |game: &Game| game.platform.window.as_ref().unwrap().gpu.fragment_forms_built();
    let before = built(&game);
    game.explore(None).unwrap();
    frames(&mut game, 8);
    // Every Enhancements row (the hub and its group pages) one step on,
    // through the options screen's keys, a frame drawn after each.
    let mut pages = vec![options::Category::Enhancements];
    pages.extend(ob_menus::frontend::enh::settings_hub::GROUPS.iter().map(|&g| options::Category::Settings(g)));
    let ff = game.platform.pads.force_feedback();
    let mut changed = 0;
    for page in pages {
        let n = options::rows_in(page, &game.settings, 0, ff, None).len();
        for i in 0..n {
            let rows = options::rows_in(page, &game.settings, 0, ff, None);
            let Some(row) = rows.get(i) else { break };
            if matches!(row.kind, options::Kind::Button) || !row.enabled {
                continue;
            }
            let mut screen = options::OptionsScreen::new_in(page, &game.settings, ff, None, 0.0);
            screen.selected = i;
            game.mode = Mode::Menu(Menu::Options(screen));
            game.menu_key(Key::Right).unwrap();
            frames(&mut game, 1);
            changed += 1;
        }
    }
    assert!(changed > 20, "the sweep changed {changed} rows");
    // Back on the reporter's rows (the sweep stepped them too) and driving.
    reporter_setup(&mut game);
    game.explore(None).unwrap();
    frames(&mut game, 8);
    let after = built(&game);
    // SAFETY: as above.
    unsafe { std::env::remove_var("NFSU2_SAMPLE_MASK") };
    (after.0 - before.0, after.1 - before.1)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn no_sample_mask_shader_reaches_a_driver_that_crashes_on_them() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let (fade, mask) = flow(true);
    assert!(fade > 0, "LOD Fade's forms were made ({fade})");
    assert_eq!(mask, 0, "no sample-mask form on such a driver");
    // The control: where the driver takes them, the same flow makes them.
    let info = {
        let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
        gpu.adapter.get_info()
    };
    if ob_render::render::core::backend::sample_mask_writes_ok(info.backend, &info.driver, &info.driver_info, None) {
        let (fade, mask) = flow(false);
        assert!(fade > 0 && mask > 0, "the control makes the MSAA forms ({fade}, {mask})");
    }
}
