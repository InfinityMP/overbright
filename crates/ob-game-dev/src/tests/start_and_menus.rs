//! The start and the menus' waits (docs/original/start-and-menus.md): Skip Intro
//! Movies and Skip Title Screen, each on its own; the main menu's garage scene made while the
//! title is up draws the frames the menu made it for itself draws.
use super::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

const SIZE: (u32, u32) = (320, 240);

/// One 1/60 s display frame.
fn tick(game: &mut Game) {
    game.advance(1.0 / 60.0).unwrap();
}

fn is_movie(mode: &Mode) -> bool {
    matches!(mode, Mode::Menu(Menu::Movie(_)))
}

fn is_title(mode: &Mode) -> bool {
    matches!(mode, Mode::Menu(Menu::Splash(_)))
}

/// Off / Off: the movies, then the title (0x4C564E's hold). Skip Title
/// Screen alone: the movies, then the profile step where the title stood.
/// Skip Intro Movies alone: no movie opened, then the title. Both: the
/// profile step on the start's first tick. An older file's
/// `enh.skip_title 2` reads as both.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn skip_title_screen_leaves_out_what_it_names() {
    testkit::game();
    let mut native = Game::new().unwrap();
    assert_eq!((native.settings.enh.skip_title, native.settings.enh.skip_movies), (0, false), "native by default");
    native.mode = native.boot_screen(BootStep::Splash);
    assert!(is_title(&native.mode));
    native.mode = native.boot_screen(BootStep::Intro);
    assert!(matches!(&native.mode, Mode::Menu(Menu::Movie(m)) if m.player.is_some()), "the intro plays");

    let mut title = Game::new().unwrap();
    title.settings.enh.set_skips(false, true);
    title.mode = title.boot_screen(BootStep::Intro);
    assert!(matches!(&title.mode, Mode::Menu(Menu::Movie(m)) if m.player.is_some()), "the movies still play");
    title.mode = title.boot_screen(BootStep::Splash);
    assert!(!is_title(&title.mode) && !is_movie(&title.mode), "the profile step where the title stood");

    let mut movies = Game::new().unwrap();
    movies.settings.enh.set_skips(true, false);
    movies.mode = movies.boot_screen(BootStep::Intro);
    assert!(matches!(&movies.mode, Mode::Menu(Menu::Movie(m)) if m.player.is_none()), "no movie opened");
    movies.mode = movies.boot_screen(BootStep::Splash);
    assert!(is_title(&movies.mode), "the title screen still shows");

    let mut all = Game::new().unwrap();
    let old = ob_menus::frontend::options::Settings::from_text("enh.skip_title 2\n").enh;
    assert!(old.skip_movies && old.skip_title == 1, "an older file's value");
    all.settings.enh.set_skips(old.skip_movies, old.skip_title == 1);
    all.mode = all.boot_screen(BootStep::Blank);
    assert!(matches!(&all.mode, Mode::Menu(Menu::Movie(m)) if m.player.is_none()), "no movie opened");
    tick(&mut all);
    assert!(!is_title(&all.mode) && !is_movie(&all.mode), "the profile step on the first tick");
}

/// The frame just drawn, read back once its end is submitted (as
/// `tests::first_use`'s).
fn picture(game: &mut Game) -> Vec<u8> {
    let w = game.platform.window.as_mut().unwrap();
    w.settle();
    ob_render::render::read_back(&w.gpu, w.offscreen.as_ref().unwrap(), SIZE.0, SIZE.1)
}

/// The main menu's first six frames in a game of its own: its scene made
/// while the title is up (`ahead`) or by the menu itself.
fn menu_frames(ahead: bool) -> Vec<Vec<u8>> {
    menu_frames_with(ahead, |_| ())
}

/// [`menu_frames`] with `setup` run on the new game first (its options).
fn menu_frames_with(ahead: bool, setup: impl FnOnce(&mut Game)) -> Vec<Vec<u8>> {
    let mut game = Game::new().unwrap();
    setup(&mut game);
    let mut p = Profile::new("SCENE_AHEAD_TEST");
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(p);
    super::tick_effects::offscreen_window(&mut game, SIZE.0, SIZE.1);
    game.pacing.clock = Some(0.0);
    if ahead {
        game.mode = game.boot_screen(BootStep::Splash);
        assert!(game.loads.garage_ahead.is_some(), "made while the title is up");
        // The title's seconds: the scene is done before the menu.
        let t = std::time::Instant::now();
        while !game.loads.garage_ahead.as_ref().unwrap().is_done() {
            assert!(t.elapsed().as_secs() < 60, "the scene ahead never ended");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    game.mode = game.icon_menu(MenuKind::Main);
    let mut frames = Vec::new();
    for n in 0..6 {
        game.pacing.clock = Some(n as f64 / 60.0);
        game.step_for(1.0 / 60.0).unwrap();
        game.draw().unwrap();
        frames.push(picture(&mut game));
        if n == 0 {
            assert!(game.loads.garage_ahead.is_none(), "taken or dropped by the first tick");
            assert_eq!(game.loads.garage_ahead_taken, u32::from(ahead), "taken");
            let g = game.render.garage.as_ref().expect("the menu's scene");
            assert!(g.car.as_ref().is_some_and(|c| c.3.is_some()), "its FE car and renderer");
            assert!(g.renderer.is_some(), "its platform renderer");
        }
    }
    frames
}

/// The main menu's garage scene read while the title is up (platform,
/// lights, FE car) is taken by the menu's first tick, and the menu's
/// frames are the same pictures as a menu that made its scene itself.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_main_menus_scene_made_during_the_title_draws_the_same() {
    testkit::game();
    // Alone: the front end's cube (`fe_cube_texels`) and the output size
    // are process-wide, and another test's garage scenes or window size
    // between the two games' first ticks would change their pictures.
    ob_game::test_isolation::exclusive();
    let own = menu_frames(false);
    let ahead = menu_frames(true);
    for (n, (a, b)) in own.iter().zip(&ahead).enumerate() {
        assert!(a == b, "frame {n}: the pictures differ");
    }
    assert!(own.iter().any(|f| f.iter().any(|&v| v != 0)), "something drawn");
}

/// The front end's garage draws with the fog its own game's last drive
/// left (0x89E850; `Visuals::fog_row`), not with what another game in the
/// same process wrote: the tests run many games at once, and a drive in
/// another test between this test's two menus changed every pixel of the
/// second's fog (the flaky `the_main_menus_scene_made_during_the_title_draws_the_same`).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn another_games_drive_leaves_the_main_menus_fog_alone() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let before = menu_frames(false);
    // Another game drives (as a test running beside this one does).
    let mut other = Game::new().unwrap();
    let mut p = Profile::new("FOG_OTHER_GAME");
    p.skip_intro(&other.game_data.career, &other.game_data.root, "PEUGOT", &mut other.rng);
    other.profile = Some(p);
    super::tick_effects::offscreen_window(&mut other, SIZE.0, SIZE.1);
    other.explore(None).unwrap();
    for _ in 0..8 {
        other.step_for(1.0 / 60.0).unwrap();
        other.draw().unwrap();
    }
    let row = other.visuals.fog_row.expect("a drive in Bayview samples the fog");
    assert_eq!(Some(row), other.sim.view.as_ref().and_then(|v| v.fog.last_sample()), "the drive's own sample kept");
    drop(other);
    let after = menu_frames(false);
    for (n, (a, b)) in before.iter().zip(&after).enumerate() {
        assert!(a == b, "frame {n}: another game's drive changed the menu's picture");
    }
}

/// The main menu's garage builds its platform and FE car renderers in the
/// tick before its first frame, and they take g_TextureFiltering (custom
/// 20, `display::texture_sampler`) as it is in force then. Each game puts
/// its own in force when it starts (`Game::new`), not only at its frames:
/// another game in the same process whose last frame drew at another level
/// (a test beside this one) changed every pixel of the next menu's frames
/// (the flaky `the_main_menus_scene_made_during_the_title_draws_the_same`).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn another_games_texture_filtering_leaves_the_main_menus_picture_alone() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let before = menu_frames(false);
    // Another game draws its main menu with Texture Filtering at its lowest
    // (point sampling), and that level is left in force.
    let _ = menu_frames_with(false, |g| g.settings.custom[20] = 0);
    let s = ob_render::render::display::texture_sampler("left", 0);
    assert_eq!(s.mag_filter, wgpu::FilterMode::Nearest, "the other game's last frame left its level in force");
    let after = menu_frames(false);
    for (n, (a, b)) in before.iter().zip(&after).enumerate() {
        assert!(a == b, "frame {n}: another game's texture filtering changed the menu's picture");
    }
}
