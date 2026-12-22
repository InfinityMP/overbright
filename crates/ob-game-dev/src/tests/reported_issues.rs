//! Reported issues: asset-backed reproductions run through the live entry points (`Game::step`,
//! `Game::key`). They load the original's assets: without NFSU2_ROOT they
//! are ignored with that reason (docs/developing/testing.md). The `#[ignore]`d ones
//! also need a GPU or private XDG homes and run only on request
//! (`cargo test -- --ignored NAME`).
use super::*;
use ob_world::encounters::Outrun;
use ob_world::race::EXPLORE_REGION;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// What one first-drag run saw.
#[derive(Debug, Default)]
struct DragRun {
    scene: String,
    /// The least upright (car z axis · world z) of each rival over the run.
    min_up: Vec<f32>,
    /// The first rival tilted past 60° (z < 0.5): (rival, race clock,
    /// its drop-out status then, its hardest contact impulse so far).
    tipped: Option<(usize, f32, Option<u16>, f32)>,
    /// Rivals that dropped out (status 9 totaled / 8 blown) and when.
    dropouts: Vec<(usize, u16, f32)>,
    /// The player's finish time and the HUD's finish order then.
    finished: Option<f32>,
    hud_order: u32,
    /// 1 + the rivals home before the player (not dropped), from the
    /// rivals' own finish times.
    true_order: u32,
    rivals: Vec<(Option<f32>, Option<u16>)>,
    shifts: usize,
    nitrous_frames: usize,
}

/// Where the profile comes from.
#[derive(Clone, Copy, Debug)]
enum Start {
    Fresh(&'static str),
    Finished,
}

/// The first career drag (stage 1's first drag event) driven with the
/// player's keys: W held from the start scene on, Left Shift (Controls row
/// 4, Shift Up) tapped near the red line, Left Alt (row 7) held from
/// `nos_at` s after green; Enter tapped at `skip` of the scene's length
/// (None: the scene plays out).
fn drag_run(start: Start, hz: f32, skip: Option<f32>, nos_at: Option<f32>, seed: u32) -> DragRun {
    let mut game = Game::new().unwrap();
    match start {
        Start::Fresh(car) => {
            let mut profile = Profile::new("DRAG_REPORT_TEST");
            profile.skip_intro(&game.game_data.career, &game.game_data.root, car, &mut game.rng);
            game.profile = Some(profile);
        }
        Start::Finished => load_finished_career(&mut game).unwrap(),
    }
    game.rng = ob_core::game_rng::GameRng(seed);
    let event =
        game.game_data.career.stage_events(&game.game_data.root, 1).into_iter().find(|e| e.kind == career::EventKind::Drag).unwrap().index;
    game.start_race(event, false, false).unwrap();
    let mut run = DragRun {
        scene: game.sim.scene.as_ref().map_or("none".into(), |s| s.scene.kind.name()),
        ..Default::default()
    };
    let length = game.sim.scene.as_ref().map_or(0.0, |s| s.scene.length as f32);
    let mut skipped = skip.is_none();
    game.platform.keys.insert(KeyCode::KeyW);
    let redline = game.sim.drive.as_ref().unwrap().car.car_type.handling.engine.redline_rpm;
    let mut shift_wait = 0usize;
    let mut steer_hold = 0usize;
    let mut next_trace = 0.0f32;
    let trace = std::env::var_os("DRAG_TRACE").is_some();
    for _ in 0..(150.0 * hz) as usize {
        if !skipped && game.sim.scene.as_ref().is_some_and(|s| s.frame >= skip.unwrap() * length) {
            game.platform.keys.insert(KeyCode::Enter);
            game.key(KeyCode::Enter, &mut || {}).unwrap();
            game.platform.keys.remove(&KeyCode::Enter);
            skipped = true;
        }
        let (clock, finished) = match &game.mode {
            Mode::Race(r) => (r.timing.clock, r.racers.me.finished),
            _ => break,
        };
        if finished.is_none() && clock >= 0.0 {
            if nos_at.is_some_and(|t| clock >= t) {
                game.platform.keys.insert(KeyCode::AltLeft);
            }
            let d = game.sim.drive.as_ref().unwrap();
            if shift_wait == 0 && d.state.rpm() >= 0.95 * redline {
                game.platform.keys.insert(KeyCode::ShiftLeft);
                game.key(KeyCode::ShiftLeft, &mut || {}).unwrap();
                game.platform.keys.remove(&KeyCode::ShiftLeft);
                run.shifts += 1;
                shift_wait = (0.5 * hz) as usize;
            }
            shift_wait = shift_wait.saturating_sub(1);
            // A player changes lanes round the traffic ahead (the steering
            // keys are the drag lane events): a car within 80 m ahead and
            // 2.5 m aside of the player's line, the key away from it held
            // 0.25 s.
            if steer_hold > 0 {
                steer_hold -= 1;
                if steer_hold == 0 {
                    game.platform.keys.remove(&KeyCode::ArrowLeft);
                    game.platform.keys.remove(&KeyCode::ArrowRight);
                }
            } else if let Mode::Race(r) = &game.mode {
                let d = game.sim.drive.as_ref().unwrap();
                let (at, fwd) = (d.state.position, d.state.forward());
                let left = Vec3::Z.cross(fwd);
                let blocking = r
                    .racers.traffic
                    .iter()
                    .flat_map(|t| t.cars.iter().filter(|c| c.lane.is_some()))
                    .map(|c| c.state.position - at)
                    .find(|rel| (0.0..80.0).contains(&rel.dot(fwd)) && rel.dot(left).abs() < 2.5);
                if let Some(rel) = blocking {
                    let key = if rel.dot(left) >= 0.0 { KeyCode::ArrowRight } else { KeyCode::ArrowLeft };
                    game.platform.keys.insert(key);
                    steer_hold = (0.25 * hz) as usize;
                }
            }
        }
        let tilting =
            matches!(&game.mode, Mode::Race(r) if r.racers.rivals.iter().any(|rv| (rv.state.orientation * Vec3::Z).z < 0.9));
        if trace && (tilting || matches!(&game.mode, Mode::Race(r) if r.timing.clock >= next_trace)) {
            let Mode::Race(r) = &game.mode else { unreachable!() };
            let d = game.sim.drive.as_ref().unwrap();
            let t = d.state.drivetrain.as_ref();
            eprintln!(
                "TRACE clock={:.2} speed={:.1} gear={:?} rpm={:.0} along={:.0} totaled={} rivals={:?}",
                r.timing.clock,
                d.state.speed(),
                t.map(|t| t.gear),
                d.state.rpm(),
                r.racers.me.along,
                d.state.totaled,
                r.racers.rivals
                    .iter()
                    .map(|rv| format!(
                        "along {:.1} v {:.1} up {:.3} fin {:?} drop {:?} pos {:.1?} vel {:.1?} spin {:.2?} contacts {}",
                        rv.progress.along,
                        rv.state.velocity.length(),
                        (rv.state.orientation * Vec3::Z).z,
                        rv.progress.finished,
                        rv.progress.dropped,
                        rv.state.position,
                        rv.state.velocity,
                        rv.state.spin,
                        rv.state.contacts.len()
                    ))
                    .collect::<Vec<_>>()
            );
            next_trace = r.timing.clock.max(0.0).floor() + 1.0;
        }
        // A drawn frame at that display rate, the window's path.
        game.advance(1.0 / hz).unwrap();
        let Mode::Race(r) = &game.mode else { break };
        if run.min_up.is_empty() {
            run.min_up = vec![1.0; r.racers.rivals.len()];
        }
        for (i, rv) in r.racers.rivals.iter().enumerate() {
            let up = (rv.state.orientation * Vec3::Z).z;
            run.min_up[i] = run.min_up[i].min(up);
            if up < 0.5 && run.tipped.is_none() {
                run.tipped = Some((i, r.timing.clock, rv.progress.dropped, rv.state.hardest_impulse));
            }
            if let (Some(status), Some(at)) = (rv.progress.dropped, rv.progress.finished)
                && !run.dropouts.iter().any(|d| d.0 == i)
            {
                run.dropouts.push((i, status, at));
            }
        }
        if game.sim.drive.as_ref().unwrap().state.drivetrain.as_ref().is_some_and(|t| t.nitrous != 0) {
            run.nitrous_frames += 1;
        }
        if let (Some(t), None) = (r.racers.me.finished, run.finished) {
            run.finished = Some(t);
            run.hud_order = r.racers.me.finish_order(r.racers.rivals.iter().map(|r| &r.progress));
            run.true_order = 1 + r
                .racers.rivals
                .iter()
                .filter(|rv| rv.progress.dropped.is_none() && rv.progress.finished.is_some_and(|f| f < t))
                .count() as u32;
        }
        if run.finished.is_some() && r.racers.rivals.iter().all(|rv| rv.progress.finished.is_some()) {
            break;
        }
    }
    if let Mode::Race(r) = &game.mode {
        run.rivals = r.racers.rivals.iter().map(|rv| (rv.progress.finished, rv.progress.dropped)).collect();
    }
    run
}

/// The first drag: opponents tipping, and the finish message saying
/// second. The matrix: fresh careers in stage 1 cars and the finished-career
/// save, 60 / 144 / 240 Hz, the start scene played out or skipped with
/// Enter at 0 / 10 / 50 / 95 % of it, with and without nitrous, three
/// grid seeds.
#[test]
#[ignore = "requires original assets and isolated XDG homes"]
fn first_drag_on_keys_matrix() {
    let starts: Vec<Start> = match std::env::var("DRAG_START").as_deref() {
        Ok("finished") => vec![Start::Finished],
        Ok("fresh") => vec![Start::Fresh("PEUGOT"), Start::Fresh("COROLLA"), Start::Fresh("CORSA")],
        Ok(car) if car.starts_with("fresh:") => vec![Start::Fresh(Box::leak(car[6..].to_owned().into_boxed_str()))],
        _ => vec![Start::Fresh("PEUGOT"), Start::Fresh("COROLLA"), Start::Fresh("CORSA"), Start::Finished],
    };
    let rates: Vec<f32> = std::env::var("DRAG_HZ")
        .ok()
        .map_or(vec![60.0, 144.0, 240.0], |s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    let mut failures = Vec::new();
    let mut runs = 0;
    for &start in &starts {
        for &hz in &rates {
            let skips: Vec<Option<f32>> =
                std::env::var("DRAG_SKIPS").ok().map_or(vec![None, Some(0.0), Some(0.1), Some(0.5), Some(0.95)], |s| {
                    s.split(',').map(|x| x.parse().ok()).collect()
                });
            let seeds: Vec<u32> = std::env::var("DRAG_SEEDS")
                .ok()
                .map_or(vec![0, 4, 20261103], |s| s.split(',').filter_map(|x| x.parse().ok()).collect());
            for &skip in &skips {
                // Nitrous only where the car has a tank (the finished-career save's Lancer).
                let noses: &[Option<f32>] = if matches!(start, Start::Finished) { &[None, Some(1.5)] } else { &[None] };
                for &nos in noses {
                    for &seed in &seeds {
                        let run = drag_run(start, hz, skip, nos, seed);
                        runs += 1;
                        eprintln!(
                            "DRAG start={start:?} hz={hz} skip={skip:?} nos={nos:?} seed={seed} scene={} shifts={} nos_frames={} min_up={:?} tipped={:?} dropouts={:?} finished={:?} hud_order={} true_order={} rivals={:?}",
                            run.scene,
                            run.shifts,
                            run.nitrous_frames,
                            run.min_up,
                            run.tipped,
                            run.dropouts,
                            run.finished,
                            run.hud_order,
                            run.true_order,
                            run.rivals
                        );
                        // A rival rolling while still racing (not a totaled drop-out), the
                        // HUD order disagreeing, or no finish.
                        if run.tipped.is_some_and(|t| t.2.is_none())
                            || run.hud_order != run.true_order
                            || run.finished.is_none()
                        {
                            failures.push(format!(
                                "{start:?} {hz} {skip:?} {nos:?} {seed}: tipped {:?} order {}/{} finished {:?}",
                                run.tipped, run.hud_order, run.true_order, run.finished
                            ));
                        }
                    }
                }
            }
        }
    }
    eprintln!("first drag matrix: {runs} runs, {} failures", failures.len());
    assert!(failures.is_empty(), "{failures:#?}");
}

/// An offscreen window of `width` × `height` on the real draw path
/// (`Game::draw`), as `--bench` makes it.
fn offscreen_window(game: &mut Game, width: u32, height: u32) {
    // A window sets the process-wide output size (`qol::set_output_size`):
    // this test alone from here on (`test_isolation`).
    ob_game::test_isolation::exclusive();
    let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let offscreen = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("nitro visibility target"),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        width,
        height,
        present_mode: wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: wgpu::CompositeAlphaMode::Auto,
        view_formats: vec![],
        color_space: Default::default(),
    };
    let depth = create_depth(&gpu, width, height);
    let ui = UiRenderer::new(&gpu, format);
    game.platform.window = Some(WindowState::new(None, None, Some(offscreen), config, gpu, depth, ui));
}

/// The frame drawn as it is, then again without the player's flame
/// particles (the simulation untouched, the motion blur's level put back):
/// the pixels that differ are the flames' visible ones.
fn flame_pixels(game: &mut Game, width: u32, height: u32) -> usize {
    flame_pixels_at(game, width, height, 1.0)
}

/// [`flame_pixels`] for a frame drawn `alpha` of the way between the last
/// two world updates (the window loop's `draw_between`).
fn flame_pixels_at(game: &mut Game, width: u32, height: u32, alpha: f32) -> usize {
    let grab = |game: &mut Game| {
        let w = game.platform.window.as_mut().unwrap();
        w.settle();
        let _ = w.gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
        ob_render::render::read_back(&w.gpu, w.offscreen.as_ref().unwrap(), width, height)
    };
    let motion = game.sim.view.as_ref().unwrap().motion;
    game.draw_between(alpha).unwrap();
    let with = grab(game);
    let v = game.sim.view.as_mut().unwrap();
    v.motion = motion;
    let kept = v.effects.system.particles.clone();
    v.effects.system.particles.retain(|p| p.key != FLAME_KEY);
    game.draw_between(alpha).unwrap();
    let without = grab(game);
    game.sim.view.as_mut().unwrap().effects.system.particles = kept;
    with.chunks_exact(4)
        .zip(without.chunks_exact(4))
        .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 8))
        .count()
}

/// A new career as a player starts it (Career, Start New Career, the
/// profile prompts, the movie and the airport scene skipped with Enter),
/// to free roam in Rachel's car (DDAY_PLAYER_CAR); with `read_sms` the
/// D-Day script's SMS screens read (Enter) until it is over. Each frame
/// drawn on the window path.
fn new_career_dday(game: &mut Game, read_sms: bool) {
    let frame = |game: &mut Game| {
        game.pacing.clock = game.pacing.clock.map(|c| c + 1.0 / 60.0);
        game.step_for(1.0 / 60.0).unwrap();
        game.draw().unwrap();
    };
    let tap = |game: &mut Game, code: KeyCode| {
        game.key(code, &mut || {}).unwrap();
        game.platform.keys.insert(code);
        frame(game);
        game.platform.keys.remove(&code);
        frame(game);
    };
    game.mode = game.icon_menu(MenuKind::Main);
    tap(game, KeyCode::ArrowLeft);
    tap(game, KeyCode::Enter);
    tap(game, KeyCode::Enter);
    if matches!(game.mode, Mode::Menu(Menu::McMain(_))) {
        tap(game, KeyCode::ArrowLeft);
    }
    for _ in 0..8 {
        if matches!(game.mode, Mode::Menu(Menu::Movie(_)) | Mode::Explore) {
            break;
        }
        if matches!(&game.mode, Mode::Menu(Menu::McMain(m)) if m.step == McStep::Confirm) {
            tap(game, KeyCode::ArrowLeft);
        }
        tap(game, KeyCode::Enter);
    }
    for _ in 0..60 {
        frame(game);
    }
    tap(game, KeyCode::Enter);
    for _ in 0..60 {
        if matches!(game.mode, Mode::Explore) {
            break;
        }
        frame(game);
    }
    for _ in 0..120 {
        frame(game);
    }
    if game.sim.scene.is_some() {
        tap(game, KeyCode::Enter);
    }
    assert!(
        matches!(game.mode, Mode::Explore | Mode::Menu(Menu::SmsMailbox(_) | Menu::SmsViewer(_))),
        "free roam after the scene: {}",
        mode_name(&game.mode)
    );
    let mut n = 0;
    while read_sms && game.career_world.dday.running() && n < 60 * 60 {
        if matches!(game.mode, Mode::Menu(Menu::SmsMailbox(_) | Menu::SmsViewer(_))) && n % 60 == 59 {
            tap(game, KeyCode::Enter);
        } else {
            frame(game);
        }
        n += 1;
    }
    assert_eq!(game.sim.drive.as_ref().unwrap().car.car_type.name, "350Z", "Rachel's car");
}

/// Where the shot is fired.
#[derive(Clone, Copy, Debug)]
enum Situation {
    FreeRoam,
    AfterShop,
    AfterRace,
    AfterPause,
    Race,
    /// Rachel's car (cars "DDAY"): free roam with the D-Day script still
    /// running (its SMS unread), right after the airport scene.
    Intro,
}

/// The player's nitrous flames sometimes missing. On the window's
/// draw path at the reported sizes and Enhancements: in each active,
/// non-purge NOS frame (sampled), the flames' CPU quads and their visible
/// pixels. Needs a GPU. `NITRO_SIZES=1920x1080,…`, `NITRO_ENH="k v;k v|…"`
/// (configurations apart by `|`), `NITRO_CARS`, `NITRO_SITUATIONS`.
#[test]
#[ignore = "requires original assets, a GPU and isolated XDG homes"]
fn player_nitro_flames_visible_on_window_path() {
    let sizes: Vec<(u32, u32)> =
        std::env::var("NITRO_SIZES").ok().map_or(vec![(1920, 1080), (2560, 1440), (3840, 2160)], |s| {
            s.split(',')
                .filter_map(|x| {
                    let (a, b) = x.split_once('x')?;
                    Some((a.parse().ok()?, b.parse().ok()?))
                })
                .collect()
        });
    let enhs: Vec<String> = std::env::var("NITRO_ENH").map_or(vec![
        String::new(),
        // A reported options.txt: MSAA 8x, scale 125 %, reversed-Z, SSAO.
        "enh.render_scale 125;enh.post_aa 5;enh.sharpen 100;enh.road_reflection 2;enh.car_reflection 1024;enh.detail_distance 300;enh.car_detail 300;enh.lod_fade 1;enh.keep_loaded 1;enh.anisotropy 16;enh.reversed_z 1;enh.shadows 2;enh.reflection_rate 1;enh.ssao 100".into(),
        "enh.post_aa 7;enh.enhanced_reflections 1".into(),
        "enh.post_aa 4;enh.aa_filter 4;enh.render_scale 150".into(),
    ], |s| s.split('|').map(str::to_owned).collect());
    let cars: Vec<String> = std::env::var("NITRO_CARS").map_or(
        vec!["DDAY".into(), "PEUGOT".into(), "FINISHED".into(), "MUSTANGGT".into(), "SKYLINE".into(), "HUMMER".into()],
        |s| s.split(',').map(str::to_owned).collect(),
    );
    let situations: Vec<Situation> = match std::env::var("NITRO_SITUATIONS").as_deref() {
        Ok(s) => s
            .split(',')
            .filter_map(|x| {
                Some(match x {
                    "free" => Situation::FreeRoam,
                    "shop" => Situation::AfterShop,
                    "race_free" => Situation::AfterRace,
                    "pause" => Situation::AfterPause,
                    "race" => Situation::Race,
                    "intro" => Situation::Intro,
                    _ => return None,
                })
            })
            .collect(),
        Err(_) => vec![
            Situation::Intro,
            Situation::FreeRoam,
            Situation::AfterShop,
            Situation::AfterRace,
            Situation::AfterPause,
            Situation::Race,
        ],
    };
    let levels: Vec<u8> = std::env::var("NITRO_LEVELS")
        .ok()
        .map_or(vec![1, 3], |s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    let mut misses = Vec::new();
    let mut cases = 0;
    for &(width, height) in &sizes {
        for enh in &enhs {
            for car in &cars {
                for &level in &levels {
                    if car == "FINISHED" && level != levels[0] {
                        continue; // the save's own parts
                    }
                    for &situation in &situations {
                        let mut game = Game::new().unwrap();
                        if car == "FINISHED" {
                            load_finished_career(&mut game).unwrap();
                        } else if car == "DDAY" {
                            // A new career: the profile is made in the flow.
                        } else {
                            let mut profile = Profile::new("NITRO_WINDOW_TEST");
                            profile.skip_intro(&game.game_data.career, &game.game_data.root, car, &mut game.rng);
                            profile.perf.extend(
                                game.game_data.career
                                    .packages
                                    .iter()
                                    .filter(|p| p.category == 2 && p.level == level)
                                    .flat_map(|p| p.parts.iter().map(|x| x.id)),
                            );
                            game.profile = Some(profile);
                        }
                        ob_game::test_isolation::exclusive();
                        for line in enh.split(';').filter(|l| !l.trim().is_empty()) {
                            let (k, v) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
                            game.settings.enh.parse(k, v);
                        }
                        game.settings.apply_enhancements();
                        offscreen_window(&mut game, width, height);
                        game.pacing.clock = Some(0.0);
                        let dt = 1.0 / 60.0;
                        let step = |game: &mut Game| {
                            game.pacing.clock = game.pacing.clock.map(|c| c + f64::from(dt));
                            game.step_for(dt).unwrap();
                        };
                        match situation {
                            _ if car == "DDAY" => {
                                new_career_dday(&mut game, !matches!(situation, Situation::Intro));
                                if matches!(situation, Situation::AfterPause) {
                                    game.key(KeyCode::Escape, &mut || {}).unwrap();
                                    for _ in 0..30 {
                                        step(&mut game);
                                        game.draw().unwrap();
                                    }
                                    game.key(KeyCode::Escape, &mut || {}).unwrap();
                                }
                            }
                            Situation::Intro => unreachable!(),
                            Situation::FreeRoam => game.explore(None).unwrap(),
                            Situation::AfterShop => {
                                game.explore(None).unwrap();
                                let shop = game.game_data.career.shops.iter().position(|s| s.name == "CC_BODYSHOP_1").unwrap();
                                assert!(game.start_shop_scene(ob_sim::shop_scene::SceneKind::Enter, shop));
                                for _ in 0..30 {
                                    step(&mut game);
                                    game.draw().unwrap();
                                }
                                game.key(KeyCode::Enter, &mut || {}).unwrap();
                                for _ in 0..10 {
                                    step(&mut game);
                                    game.draw().unwrap();
                                }
                                game.explore(None).unwrap();
                                for _ in 0..600 {
                                    if game.sim.scene.is_none() {
                                        break;
                                    }
                                    step(&mut game);
                                    game.draw().unwrap();
                                }
                            }
                            Situation::AfterRace => {
                                let e = game
                                    .game_data.career
                                    .stage_events(&game.game_data.root, 1)
                                    .into_iter()
                                    .find(|e| e.kind == career::EventKind::Circuit)
                                    .unwrap()
                                    .index;
                                game.start_race(e, false, false).unwrap();
                                game.key(KeyCode::Enter, &mut || {}).unwrap();
                                for _ in 0..300 {
                                    step(&mut game);
                                    game.draw().unwrap();
                                }
                                game.explore(None).unwrap();
                            }
                            Situation::AfterPause => {
                                game.explore(None).unwrap();
                                for _ in 0..30 {
                                    step(&mut game);
                                    game.draw().unwrap();
                                }
                                game.key(KeyCode::Escape, &mut || {}).unwrap();
                                for _ in 0..30 {
                                    step(&mut game);
                                    game.draw().unwrap();
                                }
                                game.key(KeyCode::Escape, &mut || {}).unwrap();
                            }
                            Situation::Race => {
                                let e = game
                                    .game_data.career
                                    .stage_events(&game.game_data.root, 1)
                                    .into_iter()
                                    .find(|e| e.kind == career::EventKind::Sprint)
                                    .unwrap()
                                    .index;
                                game.start_race(e, false, false).unwrap();
                                for _ in 0..3600 {
                                    if game.sim.scene.is_some() {
                                        game.key(KeyCode::Enter, &mut || {}).unwrap();
                                    }
                                    step(&mut game);
                                    if matches!(&game.mode, Mode::Race(r) if r.timing.clock > 0.0) {
                                        break;
                                    }
                                }
                            }
                        }
                        game.settings.custom[10] = 1;
                        game.platform.keys.insert(KeyCode::KeyW);
                        let (mut active, mut sampled, mut no_quads, mut invisible) = (0, 0, 0, 0);
                        let mut first_miss = None;
                        let mut pixel_counts = Vec::new();
                        for frame in 0..360 {
                            if frame == 90 {
                                game.platform.keys.insert(KeyCode::AltLeft);
                            }
                            step(&mut game);
                            // A menu over the drive (the D-Day script's SMS
                            // screens) holds the drive; the key stays held.
                            if !matches!(game.mode, Mode::Explore | Mode::Race(_)) {
                                game.draw().unwrap();
                                continue;
                            }
                            let d = game.sim.drive.as_ref().unwrap();
                            let stage = d.state.drivetrain.as_ref().map_or(0, |t| t.nitrous);
                            if stage == 0
                                || ob_audio::audio::carfx::purging(stage, d.state.speed(), d.state.gas())
                                || frame % 6 != 0
                            {
                                game.draw().unwrap();
                                continue;
                            }
                            active += 1;
                            let mut flames = game.sim.view.as_ref().unwrap().effects.system.clone();
                            flames.particles.retain(|p| p.key == FLAME_KEY);
                            let axes = CameraAxes::look(d.camera.forward(), d.camera.up);
                            let quads = flames.quads(
                                &d.world.emitters,
                                d.camera.position,
                                axes.right,
                                -axes.down,
                                axes.forward,
                                ob_render::render::cull_scale(d.camera.game_fov.unwrap_or(d.camera.fov_y)),
                            );
                            let pixels = flame_pixels(&mut game, width, height);
                            sampled += 1;
                            pixel_counts.push(pixels);
                            no_quads += usize::from(quads.is_empty());
                            if pixels == 0 {
                                invisible += 1;
                                first_miss.get_or_insert((frame, quads.len()));
                            }
                        }
                        cases += 1;
                        let tank = game.sim.drive.as_ref().and_then(|d| d.state.nitrous);
                        pixel_counts.sort_unstable();
                        let median = pixel_counts.get(pixel_counts.len() / 2).copied().unwrap_or(0);
                        eprintln!(
                            "NITRO size={width}x{height} enh=[{enh}] car={car} level={level} situation={situation:?} pixels_min={:?} pixels_median={median} sampled={sampled} active={active} no_quads={no_quads} invisible={invisible} first_miss={first_miss:?} tank={tank:?}",
                            pixel_counts.first()
                        );
                        if sampled == 0 || invisible > 0 {
                            misses.push(format!("{width}x{height} [{enh}] {car} L{level} {situation:?}: sampled {sampled} invisible {invisible} {first_miss:?}"));
                        }
                    }
                }
            }
        }
    }
    eprintln!("nitro window matrix: {cases} cases, {} with misses", misses.len());
    assert!(misses.is_empty(), "{misses:#?}");
}

/// Regression for the first-drag report (ignored without NFSU2_ROOT):
/// a fresh career's first drag on the player's keys at 60 and 240 Hz, the
/// start scene skipped half way: no rival rolls while still racing, and
/// the race-over message's order is the order of the finish times.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn first_drag_on_keys_keeps_rivals_upright_and_orders_the_finish() {
    testkit::game();
    for hz in [60.0, 240.0] {
        let run = drag_run(Start::Fresh("PEUGOT"), hz, Some(0.5), None, 4);
        assert!(run.finished.is_some(), "{hz} Hz: the player finishes: {run:?}");
        assert!(run.tipped.is_none_or(|t| t.2.is_some()), "{hz} Hz: a racing rival rolled: {run:?}");
        assert_eq!(run.hud_order, run.true_order, "{hz} Hz: {run:?}");
    }
}

/// 0x615CD0 (verified): a flame burst sits at the exhaust marker's
/// position with the CARFX_NITRO template's own axes, whatever the
/// marker's; with the gas off (0x5ECDC0) it does not fire at all. Rachel's
/// car (DDAY_PLAYER_CAR, the reported car), with its wide
/// body's LEFT_EXHAUST / RIGHT_EXHAUST markers. Runs with NFSU2_ROOT.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn rachels_flames_burst_at_exhaust_positions_with_template_axes() {
    let root = testkit::game_root();
    let world = World::load(&root, "L4RA").unwrap();
    let globalb = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").unwrap();
    let preset = ob_assets::car::parse_presets(&globalb).into_iter().find(|p| p.name == career::DDAY_PLAYER_CAR).unwrap();
    let car = Car::load_with(&root, &preset.car, &preset.installed()).unwrap();
    assert_eq!(car.exhausts.len(), 2, "the wide body's two exhaust markers");
    let group = ob_formats::formats::hash::bin_hash("CARFX_NITRO");
    let templates = world.emitters.group_templates(group);
    assert_eq!(templates.len(), 1);
    let (d, own) = templates[0];
    assert_eq!(world.emitters.descriptions[d].marker_group, 10, "render +0x548 + 8·10 = +0x598, the exhaust list");
    for gas in [1.0, 0.0] {
        let mut state = CarState::new(Vec3::new(0.0, 0.0, 1.0), 0.7);
        state.velocity = state.forward() * 20.0;
        state.publish_forward_speed();
        let mut drivetrain = ob_assets::handling::Drivetrain::new(&car.car_type.handling);
        drivetrain.nitrous = 1;
        state.drivetrain = Some(drivetrain);
        state.set_gas(gas);
        let mut fx = Effects::default();
        fx.step(&world, state.position - state.forward() * 6.0, &[Some((&car, &state))], &[], 1.0 / 60.0, &crate::sim::TickSettings::take(&[0; 22]));
        if gas == 0.0 {
            assert!(fx.flames.is_empty(), "off the gas the shot purges (0x5ECDC0)");
            continue;
        }
        let body = glam::Mat4::from_rotation_translation(state.orientation, state.position);
        for (mi, m) in car.exhausts.iter().enumerate() {
            let e = &fx.flames[&(0, d, mi)];
            let want = body
                * glam::Mat4::from_cols(
                    own.x_axis.truncate().extend(0.0),
                    own.y_axis.truncate().extend(0.0),
                    own.z_axis.truncate().extend(0.0),
                    m.w_axis,
                );
            assert!(e.transform.abs_diff_eq(want, 1e-5), "marker {mi}: {:?} vs {want:?}", e.transform);
        }
        assert!(
            fx.system.particles.iter().filter(|p| p.key == FLAME_KEY).count() >= 2 * 8 - 2,
            "about rate 8 a marker"
        );
    }
}

/// Diagnostic beside the original (Wine, Quick Race drag, first track,
/// defaults: traffic Minimum, 3 opponents; the player standing on the
/// grid; racer status words read from race status [0x890118] +0xBD0 →
/// racer +0x10): the rivals' finish statuses after 90 s. `QR_SEEDS`.
#[test]
#[ignore = "requires original assets; diagnostic"]
fn quick_drag_standing_rival_statuses() {
    let seeds: Vec<u32> = std::env::var("QR_SEEDS")
        .ok()
        .map_or((0..12).collect(), |s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    let (mut runs, mut totaled, mut finished) = (0, 0, 0);
    for seed in seeds {
        let mut game = Game::new().unwrap();
        game.rng = ob_core::game_rng::GameRng(seed);
        game.quick.tracks = game.quick_track_select(screens::QrMode::Drag, 0.0);
        let event = game.quick_event(screens::QrMode::Drag);
        game.quick.car = Some("PEUGOT".into());
        game.start_race(event, true, false).unwrap();
        game.key(KeyCode::Enter, &mut || {}).unwrap();
        for _ in 0..60 * 100 {
            game.step_for(1.0 / 60.0).unwrap();
            if matches!(&game.mode, Mode::Race(r) if r.timing.clock > 90.0) {
                break;
            }
        }
        let Mode::Race(r) = &game.mode else { panic!("race over") };
        let st: Vec<_> = r
            .racers.rivals
            .iter()
            .map(|rv| (rv.progress.finished.map(|t| (t * 10.0).round() / 10.0), rv.progress.dropped))
            .collect();
        runs += 1;
        totaled += st.iter().filter(|s| s.1 == Some(9)).count();
        finished += st.iter().filter(|s| s.0.is_some() && s.1.is_none()).count();
        eprintln!(
            "QRDRAG seed={seed} track={} traffic={:?} rivals={st:?}",
            game.game_data.career.events[r.event].track,
            r.racers.traffic.as_ref().map(|t| t.cars.len())
        );
    }
    eprintln!("QRDRAG runs={runs} rivals finished={finished} totaled={totaled}");
}

/// The drag traffic at the green (the original under Wine, Quick Race
/// drag: cars on the MeloMvr through the countdown, every car on its
/// TrafficMover at the first sample of race state 4): a Quick Race drag's
/// traffic cars that took the MeloMvr before the green all leave it at
/// the green when the world under them is loaded (`traffic_green`, the
/// resume 0x409A30). Before the port they stayed on it, standing, and
/// the placer's first pass found them a jam (0x4112A0) and placed nothing.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn quick_drag_traffic_leaves_the_melomvr_at_the_green() {
    testkit::game();
    let mut seen_melo = false;
    for seed in 0..4u32 {
        let mut game = Game::new().unwrap();
        game.rng = ob_core::game_rng::GameRng(seed);
        game.quick.tracks = game.quick_track_select(screens::QrMode::Drag, 0.0);
        let event = game.quick_event(screens::QrMode::Drag);
        game.quick.car = Some("PEUGOT".into());
        game.start_race(event, true, false).unwrap();
        game.key(KeyCode::Enter, &mut || {}).unwrap();
        let mut green = false;
        for _ in 0..60 * 60 {
            game.step_for(1.0 / 60.0).unwrap();
            let Mode::Race(r) = &game.mode else { panic!("seed {seed}: the race ended") };
            let Some(t) = r.racers.traffic.as_ref() else { break };
            let placed = || t.cars.iter().filter(|c| c.lane.is_some() && c.state.streamed);
            if r.timing.clock < 0.0 {
                seen_melo |= placed().any(|c| c.state.melo.is_some());
                continue;
            }
            let on_melo: Vec<usize> = t
                .cars
                .iter()
                .enumerate()
                .filter(|(_, c)| c.lane.is_some() && c.state.streamed && c.mover.is_none() && c.belt.belt.is_none())
                .map(|(i, _)| i)
                .collect();
            assert!(on_melo.is_empty(), "seed {seed}: cars still on the MeloMvr at the green: {on_melo:?}");
            green = true;
            break;
        }
        assert!(green, "seed {seed}: no green");
    }
    assert!(seen_melo, "no traffic car took the MeloMvr before the green in seeds 0..4: the test proves nothing");
}

/// The nitro tests' order for the drive's effects (the step and the
/// window's draw), set again around each update: a drive the update
/// rebuilds starts on `EffectsOrder::NATIVE`.
fn set_effects_order(game: &mut Game, order: EffectsOrder) {
    if let Some(d) = game.sim.view.as_mut() {
        d.effects.order = order;
    }
}

/// The player's flames went missing at
/// higher frame rates. The window loop (`Game::advance` + `draw_between`,
/// the 1/60 s world cadence with interpolated drawing) at 60 / 120 / 144 /
/// 240 / 360 Hz frame intervals: every drawn frame of an active, non-purge
/// shot must show flame pixels. Needs a GPU. `NITRO_HZ`, `NITRO_CARS`
/// (PEUGOT, DDAY = Rachel's 350Z after the intro).
#[test]
#[ignore = "requires original assets, a GPU and isolated XDG homes"]
fn player_nitro_flames_visible_at_display_rates() {
    let rates: Vec<f32> = std::env::var("NITRO_HZ")
        .ok()
        .map_or(vec![60.0, 120.0, 144.0, 240.0, 360.0], |s| s.split(',').filter_map(|x| x.parse().ok()).collect());
    let cars: Vec<String> =
        std::env::var("NITRO_CARS").map_or(vec!["PEUGOT".into()], |s| s.split(',').map(str::to_owned).collect());
    let (width, height) = env_size("NITRO_SIZE").unwrap_or((1920, 1080));
    let mut misses = Vec::new();
    // NITRO_OLD=1: the behaviour before the fixes (flames emitted before
    // the particle update, carried particles not blended), to compare.
    let old = std::env::var_os("NITRO_OLD").is_some();
    let order = if old { EffectsOrder::BEFORE_FIXES } else { EffectsOrder::NATIVE };
    for car in &cars {
        for &hz in &rates {
            let mut game = Game::new().unwrap();
            offscreen_window(&mut game, width, height);
            game.pacing.clock = Some(0.0);
            if car == "DDAY" {
                new_career_dday(&mut game, true);
            } else {
                let mut profile = Profile::new("NITRO_RATE_TEST");
                profile.skip_intro(&game.game_data.career, &game.game_data.root, car, &mut game.rng);
                profile.perf.extend(
                    game.game_data.career
                        .packages
                        .iter()
                        .filter(|p| p.category == 2 && p.level == 1)
                        .flat_map(|p| p.parts.iter().map(|x| x.id)),
                );
                game.profile = Some(profile);
                game.explore(None).unwrap();
            }
            game.settings.custom[10] = 1;
            game.platform.keys.insert(KeyCode::KeyW);
            let (mut drawn, mut active, mut invisible, mut pixels) = (0usize, 0usize, 0usize, Vec::new());
            let mut by_alpha: Vec<(f32, usize)> = Vec::new();
            let mut t = 0.0f32;
            while t < 5.0 {
                if t >= 1.5 {
                    game.platform.keys.insert(KeyCode::AltLeft);
                }
                let interval = 1.0 / hz;
                game.pacing.clock = game.pacing.clock.map(|c| c + f64::from(interval));
                set_effects_order(&mut game, order);
                let alpha = game.advance(interval).unwrap();
                set_effects_order(&mut game, order);
                t += interval;
                drawn += 1;
                let d = game.sim.drive.as_ref().unwrap();
                let stage = d.state.drivetrain.as_ref().map_or(0, |x| x.nitrous);
                if stage == 0
                    || ob_audio::audio::carfx::purging(stage, d.state.speed(), d.state.gas())
                    || !matches!(game.mode, Mode::Explore)
                {
                    game.draw_between(alpha).unwrap();
                    continue;
                }
                active += 1;
                let n = flame_pixels_at(&mut game, width, height, alpha);
                pixels.push(n);
                by_alpha.push((alpha, n));
                if n == 0 {
                    invisible += 1;
                }
            }
            pixels.sort_unstable();
            let low_alpha: Vec<_> = by_alpha.iter().filter(|x| x.0 < 0.5).map(|x| x.1).collect();
            let high_alpha: Vec<_> = by_alpha.iter().filter(|x| x.0 >= 0.5).map(|x| x.1).collect();
            let mean = |v: &[usize]| if v.is_empty() { 0.0 } else { v.iter().sum::<usize>() as f32 / v.len() as f32 };
            eprintln!(
                "RATE car={car} hz={hz} drawn={drawn} active={active} invisible={invisible} min={:?} median={:?} mean_alpha_lt_half={:.0} mean_alpha_ge_half={:.0}",
                pixels.first(),
                pixels.get(pixels.len() / 2),
                mean(&low_alpha),
                mean(&high_alpha)
            );
            if active == 0 || invisible > 0 {
                misses.push(format!("{car} {hz} Hz: {invisible} of {active} drawn active frames without flame pixels"));
            }
        }
    }
    assert!(misses.is_empty(), "{misses:#?}");
}

/// The player's flames went missing at
/// high speed. The first career drag on the finished-career save's Lancer (NOS fitted) on
/// the player's keys (W, Left Shift near the red line, Left Alt from 1.5 s
/// after the green), drawn through the window loop at `NITRO_LOOP` (60 /
/// 144 Hz frame intervals through `advance` + `draw_between`, or "step":
/// fixed 1/60 s `Game::step` + plain draws): per drawn active frame the
/// flames' visible pixels, by speed band. `NITRO_OLD=1`: before the fixes.
/// `NITRO_LOOP` also takes 30 / 120 / 200 and
/// "jitter" (2–34 ms frames), `NITRO_SETTINGS=<options.txt>` a play setup's
/// World Detail / Enhancements lines.
#[test]
#[ignore = "requires original assets, a GPU and isolated XDG homes"]
fn player_nitro_flames_visible_at_speed() {
    let old = std::env::var_os("NITRO_OLD").is_some();
    let order = if old { EffectsOrder::BEFORE_FIXES } else { EffectsOrder::NATIVE };
    let (width, height) = env_size("NITRO_SIZE").unwrap_or((1920, 1080));
    let loops: Vec<String> = std::env::var("NITRO_LOOP")
        .map_or(vec!["step".into(), "60".into(), "144".into()], |s| s.split(',').map(str::to_owned).collect());
    let mut misses = Vec::new();
    for lp in &loops {
        let mut game = Game::new().unwrap();
        offscreen_window(&mut game, width, height);
        load_finished_career(&mut game).unwrap();
        game.rng = ob_core::game_rng::GameRng(4);
        let event = game
            .game_data.career
            .stage_events(&game.game_data.root, 1)
            .into_iter()
            .find(|e| e.kind == career::EventKind::Drag)
            .unwrap()
            .index;
        game.start_race(event, false, false).unwrap();
        game.key(KeyCode::Enter, &mut || {}).unwrap();
        game.settings.custom[10] = 1;
        // NITRO_SETTINGS=<options.txt>: its World Detail custom values and
        // Enhancements lines for the run (a play setup, e.g. a
        // saved options.txt); default Original.
        if let Some(text) = std::env::var_os("NITRO_SETTINGS").and_then(|f| std::fs::read_to_string(f).ok()) {
            for line in text.lines() {
                let (k, v) = line.trim().split_once(' ').unwrap_or((line.trim(), ""));
                if let Some(n) = k.strip_prefix("custom.").and_then(|n| n.parse::<usize>().ok())
                    && let (Some(slot), Ok(v)) = (game.settings.custom.get_mut(n), v.parse())
                {
                    *slot = v;
                } else if k.starts_with("enh.") {
                    game.settings.enh.parse(k, v);
                }
            }
            game.settings.apply_enhancements();
        }
        game.pacing.clock = Some(0.0);
        game.platform.keys.insert(KeyCode::KeyW);
        let redline = game.sim.drive.as_ref().unwrap().car.car_type.handling.engine.redline_rpm;
        // "jitter": frame intervals drawn from 2–34 ms (a fixed LCG).
        let jitter = lp == "jitter";
        let mut lcg = 0x1234_5678u32;
        let base = if lp == "step" || jitter { 1.0 / 60.0 } else { 1.0 / lp.parse::<f32>().unwrap() };
        let mut interval = base;
        let mut bands: std::collections::BTreeMap<u32, (usize, usize, usize)> = Default::default();
        let mut shift_wait = 0.0f32;
        let mut elapsed = 0.0f32;
        while elapsed < 40.0 {
            if jitter {
                lcg = lcg.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                interval = 0.002 + 0.032 * (lcg >> 8) as f32 / (1u32 << 24) as f32;
            }
            elapsed += interval;
            let (clock, done) = match &game.mode {
                Mode::Race(r) => (r.timing.clock, r.racers.me.finished.is_some()),
                _ => break,
            };
            if done {
                break;
            }
            if clock >= 1.5 {
                game.platform.keys.insert(KeyCode::AltLeft);
            }
            shift_wait -= interval;
            if clock >= 0.0 && shift_wait <= 0.0 && game.sim.drive.as_ref().unwrap().state.rpm() >= 0.95 * redline {
                game.key(KeyCode::ShiftLeft, &mut || {}).unwrap();
                shift_wait = 0.5;
            }
            game.pacing.clock = game.pacing.clock.map(|c| c + f64::from(interval));
            set_effects_order(&mut game, order);
            let alpha = if lp == "step" {
                game.step_for(interval).unwrap();
                1.0
            } else {
                game.advance(interval).unwrap()
            };
            set_effects_order(&mut game, order);
            let d = game.sim.drive.as_ref().unwrap();
            let stage = d.state.drivetrain.as_ref().map_or(0, |x| x.nitrous);
            let kmh = d.state.speed() * 3.6;
            if stage == 0
                || ob_audio::audio::carfx::purging(stage, d.state.speed(), d.state.gas())
                || game.sim.scene.is_some()
            {
                game.draw_between(alpha).unwrap();
                continue;
            }
            let n = flame_pixels_at(&mut game, width, height, alpha);
            let b = bands.entry((kmh / 50.0) as u32 * 50).or_default();
            b.0 += 1;
            b.1 += usize::from(n == 0);
            b.2 += n;
        }
        for (band, (frames, invisible, pixels)) in &bands {
            eprintln!(
                "SPEED loop={lp} old={old} band={band}-{} km/h frames={frames} invisible={invisible} mean_pixels={}",
                band + 50,
                pixels / (*frames).max(1)
            );
            if *invisible > 0 {
                misses.push(format!("{lp} {band} km/h: {invisible} of {frames}"));
            }
        }
        assert!(!bands.is_empty(), "{lp}: no active nitrous frame");
    }
    assert!(misses.is_empty(), "{misses:#?}");
}

/// The flame at speed (0x609CF0: the particle update 0x492E10 before the
/// cars' updates 0x5F5740 that emit): a burst at 50 m/s sits at the
/// exhaust, not a frame's travel (0.83 m) ahead of it inside the body. A
/// scene's CARFX_NITRO intensity 2 (SEQ_CAR_NITRO) bursts twice the
/// particles of a shot. Rachel's 350Z; runs with NFSU2_ROOT.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn flames_stay_at_the_exhaust_at_speed_and_scene_flames_fire() {
    let root = testkit::game_root();
    let world = World::load(&root, "L4RA").unwrap();
    let globalb = ob_core::game_fs::read(&root, "GLOBAL/GLOBALB.BUN").unwrap();
    let preset = ob_assets::car::parse_presets(&globalb).into_iter().find(|p| p.name == career::DDAY_PLAYER_CAR).unwrap();
    let car = Car::load_with(&root, &preset.car, &preset.installed()).unwrap();
    let mut state = CarState::new(Vec3::new(0.0, 0.0, 1.0), 0.3);
    state.velocity = state.forward() * 50.0;
    state.publish_forward_speed();
    let mut drivetrain = ob_assets::handling::Drivetrain::new(&car.car_type.handling);
    drivetrain.nitrous = 1;
    state.drivetrain = Some(drivetrain);
    state.set_gas(1.0);
    let body = glam::Mat4::from_rotation_translation(state.orientation, state.position);
    let exhausts: Vec<Vec3> = car.exhausts.iter().map(|m| body.transform_point3(m.w_axis.truncate())).collect();
    let ahead = |fx: &Effects| {
        fx.system
            .particles
            .iter()
            .filter(|p| p.key == FLAME_KEY)
            .map(|p| exhausts.iter().map(|e| (p.position - *e).dot(state.forward())).fold(f32::INFINITY, f32::min))
            .fold(f32::NEG_INFINITY, f32::max)
    };
    let mut fx = Effects::default();
    fx.step(&world, state.position - state.forward() * 6.0, &[Some((&car, &state))], &[], 1.0 / 60.0, &crate::sim::TickSettings::take(&[0; 22]));
    let shot = fx.system.particles.iter().filter(|p| p.key == FLAME_KEY).count();
    assert!(shot >= 2 * 8 - 2, "a burst at each exhaust: {shot}");
    assert!(ahead(&fx) < 0.1, "newest flame {} m ahead of the exhaust", ahead(&fx));
    // The order before the fix, for contrast: a frame's travel ahead.
    let mut old = Effects::default();
    old.step_in_order(
        &world,
        state.position - state.forward() * 6.0,
        &[Some((&car, &state))],
        &[],
        EffectsOrder { emit_before_update: true, ..EffectsOrder::NATIVE },
        1.0 / 60.0,
        &crate::sim::TickSettings::take(&[0; 22]),
    );
    assert!(ahead(&old) > 0.6, "emit-then-move put it {} m ahead", ahead(&old));
    // A standing scene car with SEQ_CAR_NITRO's intensity 2 and no shot.
    let mut still = CarState::new(Vec3::new(0.0, 0.0, 1.0), 0.3);
    still.publish_forward_speed();
    let mut scene = Effects::default();
    scene.step(&world, still.position - still.forward() * 6.0, &[Some((&car, &still))], &[2.0], 1.0 / 30.0, &crate::sim::TickSettings::take(&[0; 22]));
    let n = scene.system.particles.iter().filter(|p| p.key == FLAME_KEY).count();
    assert!(n >= 2 * 16 - 2, "intensity 2 bursts 16 a marker: {n}");
    let mut none = Effects::default();
    none.step(&world, still.position - still.forward() * 6.0, &[Some((&car, &still))], &[0.0], 1.0 / 30.0, &crate::sim::TickSettings::take(&[0; 22]));
    assert!(none.system.particles.iter().all(|p| p.key != FLAME_KEY));
    // The shipped scenes carry the records (IntroNis25: car 4 at 0 → 2..5).
    let track = ob_core::game_fs::read_to_string(&root, "NIS/Scene_IntroNis25_EvtTrk.txt").unwrap();
    let ev = ob_sim::shop_scene::effects::parse(&track);
    assert_eq!(ob_sim::shop_scene::effects::intensity(&ev, 4, ob_sim::shop_scene::effects::NITRO, 3.0), 2.0);
    assert_eq!(ob_sim::shop_scene::effects::intensity(&ev, 4, ob_sim::shop_scene::effects::NITRO, 5.5), 0.0);
}

/// The opponents' flames on the start line. A
/// race start scene with SEQ_CAR_NITRO (`NFSU2_INTRO_NIS`, default 25:
/// car 4 at frames 0, 4, 18, 30, 68, 100, car 2 at 87) on the window path:
/// per drawn update the scene cars' flame particles and their visible
/// pixels. Needs a GPU.
#[test]
#[ignore = "requires original assets, a GPU, isolated XDG homes and NFSU2_INTRO_NIS"]
fn start_scene_flames_visible() {
    let (width, height) = env_size("NITRO_SIZE").unwrap_or((1920, 1080));
    let mut game = Game::new().unwrap();
    offscreen_window(&mut game, width, height);
    game.settings.custom[10] = 1;
    let mode = screens::QrMode::Circuit;
    game.quick.tracks = game.quick_track_select(mode, 0.0);
    let event = game.quick_event(mode);
    game.quick.car = Some("PEUGOT".into());
    game.start_race(event, true, false).unwrap();
    let scene = game.sim.scene.as_ref().map(|s| s.scene.kind.name()).unwrap_or_default();
    let (mut with_particles, mut visible, mut frames) = (0, 0, 0);
    let mut log = Vec::new();
    while game.sim.scene.is_some() && frames < 400 {
        game.step_for(1.0 / 30.0).unwrap();
        frames += 1;
        let d = game.sim.view.as_ref().unwrap();
        let n = d.effects.system.particles.iter().filter(|p| p.key >= FLAME_KEY && p.key < FLAME_KEY + 8).count();
        if n == 0 {
            game.draw().unwrap();
            continue;
        }
        with_particles += 1;
        // The flame pixels: the frame with and without every car's flame.
        let grab = |game: &mut Game| {
            let w = game.platform.window.as_mut().unwrap();
            w.settle();
            let _ = w.gpu.device.poll(wgpu::PollType::Wait { submission_index: None, timeout: None });
            ob_render::render::read_back(&w.gpu, w.offscreen.as_ref().unwrap(), width, height)
        };
        let motion = game.sim.view.as_ref().unwrap().motion;
        game.draw().unwrap();
        let a = grab(&mut game);
        let d = game.sim.view.as_mut().unwrap();
        d.motion = motion;
        let kept = d.effects.system.particles.clone();
        d.effects.system.particles.retain(|p| !(p.key >= FLAME_KEY && p.key < FLAME_KEY + 8));
        game.draw().unwrap();
        let b = grab(&mut game);
        game.sim.view.as_mut().unwrap().effects.system.particles = kept;
        let px = a
            .chunks_exact(4)
            .zip(b.chunks_exact(4))
            .filter(|(x, y)| x.iter().zip(y.iter()).any(|(p, q)| p.abs_diff(*q) > 8))
            .count();
        visible += usize::from(px > 0);
        log.push((game.sim.scene.as_ref().map_or(-1.0, |s| s.frame), n, px));
    }
    eprintln!(
        "SCENE {scene}: {frames} updates, {with_particles} with flame particles, {visible} with visible flame pixels; (frame, particles, pixels) {log:?}"
    );
    assert!(with_particles > 0, "{scene}: no scene flame fired");
    assert!(visible > 0, "{scene}: no flame visible");
}

/// Outrun rivals did not switch into race mode and were much easier than
/// in the original. Native: while the manager tries to engage (state 3) every
/// encounter car runs goal 9 (0x42A860 → 0x428630) whose slot +0x4C
/// (0x40DC00, table 0x81E378) caps the driver's speed — 40 mph beyond
/// 100 m of a standing player, 60 mph within (observed under Wine: 17.881
/// / 26.822 m/s); at the challenge (0x607190) the challenged car gets goal
/// 6 and race state 7's target (0x41C5E0: the route's speed × 0.84 while
/// leading, slot +0x4C = 0x40DDD0 = 1e9, no cap). So the rival visibly
/// changes gear from a cruise to race pace. Before the fix
/// the clone had no cap: the car cruised at 0.75 × its race target and the
/// challenge raised that by 0.84 / 0.75 = 1.12 only — the issue. Reverting
/// the cap (`goal9_think`, `f.state == 3`) fails the ratio below.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn outrun_rival_switches_from_pursuit_cruise_to_race_pace() {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("OutrunRaceMode");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    let e = game.sim.encounters.as_mut().unwrap();
    e.ready();
    assert!(!e.cars.is_empty(), "an encounter racer");
    let routes = e.routes.clone();
    let d = game.sim.drive.as_ref().unwrap();
    assert!(d.state.velocity.length() < 0.5, "the player stands");
    let player = d.state.position.truncate();
    // A straight racing-line point (flag 0x800) over 150 m from the player.
    let (position, direction) = routes
        .file
        .records
        .iter()
        .enumerate()
        .flat_map(|(i, record)| {
            record.points.iter().enumerate().filter(|(_, p)| p.flags & 0x800 != 0).map(move |(cp, _)| (i, cp))
        })
        .map(|(rec, cp)| (routes.file.records[rec].points[cp].position, routes.file.direction(rec, cp, false)))
        .find(|(p, _)| p.truncate().distance(player) > 150.0)
        .unwrap();
    let r = &mut e.cars[0];
    r.active = true;
    r.state = CarState::new(position, direction.y.atan2(direction.x));
    r.state.velocity = direction.extend(0.0) * 20.0;
    r.state.publish_forward_speed();
    r.route = ob_sim::ai::route::RacerRoute::start(&routes, position, direction);
    r.controller = Default::default();
    let ai = game.sim.ai.as_ref().unwrap();
    let node = e.player_node(&d.state);
    e.state = 3;
    for _ in 0..6 {
        e.think(ai, 1.0 / 60.0, d, node, &[], None);
    }
    let cruise = e.cars[0].driver_plan.1;
    let distance = e.cars[0].state.position.truncate().distance(player);
    let cap = ob_sim::outrun::pursuit_cap(distance, 0.0);
    assert!(cruise <= cap + 1e-3, "goal 9 cruise {cruise} m/s above the 0x40DC00 cap {cap} at {distance:.0} m");
    // The challenge: goal 6 for the challenged car, which leads.
    e.state = 4;
    e.outrun = Some(Outrun { opponent: 0, clock: 0.0, start_tick: 4000, player: 10.0, rival: 0.0, player_leads: false });
    for _ in 0..6 {
        e.think(ai, 1.0 / 60.0, d, node, &[], None);
    }
    let race = e.cars[0].driver_plan.1;
    eprintln!("outrun race mode: cruise {cruise:.3} m/s (cap {cap:.3} at {distance:.0} m), race {race:.3} m/s");
    assert!(race >= 1.5 * cruise, "the challenge must switch to race pace: cruise {cruise:.2} → race {race:.2} m/s");
}

/// A career race on the free-roam drive (the same region and car: the drive
/// is kept) hides the marker effects: the original's per-frame gate
/// (0x605790: race type 0x89E7B0 non-zero → 0x605C37 turns all 12 slots
/// off) takes the event, game-tip (SMS) and cash markers off together.
/// Back in free roam the marker update places them again.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn race_on_the_free_roam_drive_hides_the_markers() {
    testkit::game();
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("RACE_MARKERS_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    let tip = MARKER_EFFECTS.iter().position(|e| e.2 == "XEE_GAME_TIP").unwrap();
    let t = {
        let p = game.profile.as_ref().unwrap();
        *game.sim.route_triggers.tips().find(|t| p.tip_pending(&game.game_data.career, t.name)).expect("an unsent engage tip")
    };
    let near = |g: &mut Game| {
        let d = g.sim.drive.as_mut().unwrap();
        d.state.position = (t.position.truncate() + glam::Vec2::new(30.0, 0.0)).extend(d.state.position.z);
        g.marker_effects();
    };
    let lit = |g: &Game| g.sim.view.as_ref().unwrap().effects.markers.iter().filter(|m| m.is_some()).count();
    near(&mut game);
    assert!(game.sim.view.as_ref().unwrap().effects.markers[tip].is_some(), "free roam: the tip's marker");
    let event = game
        .game_data
        .career
        .stage_events(&game.game_data.root, 1)
        .iter()
        .find(|e| {
            e.kind == career::EventKind::Sprint
                && game.game_data.career.tracks.get(&e.races[0].0).is_some_and(|t| t.region == EXPLORE_REGION)
        })
        .map(|e| e.index)
        .expect("a city sprint");
    game.start_race(event, false, false).unwrap();
    assert!(matches!(game.mode, Mode::Race(_)), "racing");
    assert!(lit(&game) > 0, "the race kept the free-roam drive (the path this covers)");
    game.particle_effects(1.0 / 60.0, &crate::sim::TickSettings::take(&game.settings.custom));
    assert_eq!(lit(&game), 0, "no marker effect in the race's first world update");
    game.particle_effects(1.0 / 60.0, &crate::sim::TickSettings::take(&game.settings.custom));
    assert_eq!(lit(&game), 0, "nor later");
    game.mode = Mode::Explore;
    near(&mut game);
    assert!(game.sim.view.as_ref().unwrap().effects.markers[tip].is_some(), "free roam again: the tip's marker back");
}

/// A magazine / DVD photo shoot's showcase hides the map markers: the
/// original's showcase constructor (0x4CE770 → 0x501290(1) at 0x4CE9C0 →
/// 0x6022B0) frees all 12 marker slots and stops their update until the
/// leave (0x499FA0 → 0x501290(0)); the camera icon (XEE_SHOWCASE) must not
/// float in front of the car in the photo. Back in free roam the markers
/// come back.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn showcase_hides_the_markers() {
    testkit::game();
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("SHOWCASE_MARKERS_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    let camera = MARKER_EFFECTS.iter().position(|e| e.2 == "XEE_SHOWCASE").unwrap();
    // A showcase milestone (kind 1 or 2) whose spot is on this map, offered.
    let (h, spot) = game
        .game_data
        .career
        .milestones
        .iter()
        .filter(|m| matches!(m.kind, 1 | 2))
        .find_map(|m| game.sim.route_triggers.iter().find(|t| t.name == m.spot).map(|t| (m.hash, *t)))
        .expect("a showcase shoot's spot");
    game.profile.as_mut().unwrap().offered.insert(h);
    let near = |g: &mut Game, at: Vec3| {
        let d = g.sim.drive.as_mut().unwrap();
        d.state.position = (at.truncate() + glam::Vec2::new(30.0, 0.0)).extend(d.state.position.z);
        // The camera by the car: the particles are emitted near a view.
        d.camera.position = d.state.position + Vec3::Z * 3.0;
        g.marker_effects();
    };
    let lit = |g: &Game| g.sim.view.as_ref().unwrap().effects.markers.iter().filter(|m| m.is_some()).count();
    let keyed = |g: &Game| {
        let s = &g.sim.view.as_ref().unwrap().effects.system;
        s.particles.iter().filter(|p| (MARKER_KEY..MARKER_KEY + 12).contains(&p.key)).count()
    };
    near(&mut game, spot.position);
    assert!(game.sim.view.as_ref().unwrap().effects.markers[camera].is_some(), "free roam: the camera icon");
    let settings = crate::sim::TickSettings::take(&game.settings.custom);
    for _ in 0..30 {
        game.particle_effects(1.0 / 60.0, &settings);
    }
    assert!(keyed(&game) > 0, "the icon emits in free roam");
    game.shoot_accept(h);
    assert!(matches!(game.mode, Mode::Menu(Menu::Showcase(_))), "the shoot opens the showcase");
    assert_eq!(lit(&game), 0, "no marker effect in the showcase");
    assert_eq!(keyed(&game), 0, "nor any of their particles");
    game.particle_effects(1.0 / 60.0, &settings);
    assert_eq!((lit(&game), keyed(&game)), (0, 0), "nor later in the showcase");
    // The leave: free roam again, the markers placed again (a pending tip).
    game.mode = Mode::Explore;
    let tip = MARKER_EFFECTS.iter().position(|e| e.2 == "XEE_GAME_TIP").unwrap();
    let t = {
        let p = game.profile.as_ref().unwrap();
        *game.sim.route_triggers.tips().find(|t| p.tip_pending(&game.game_data.career, t.name)).expect("an unsent engage tip")
    };
    near(&mut game, t.position);
    assert!(game.sim.view.as_ref().unwrap().effects.markers[tip].is_some(), "free roam again: the markers back");
}

/// The first intro race (stage 0's first circuit in Rachel's 350Z,
/// DDAY_PLAYER_CAR), driven as the window does, with the nitrous key held
/// from the start scene's second 0.5 on: as in the original (observed
/// under Wine), nothing fires under the scene's camera and the key held
/// on into the countdown starts nothing either; let go and pressed again
/// in the countdown, a shot starts (at a standstill the purge). The run
/// without the key keeps its tank too. Needs a GPU.
#[test]
#[ignore = "requires original assets, a GPU and isolated XDG homes"]
fn race_start_nitro_waits_for_the_countdown() {
    for nitro in [false, true] {
        let mut game = Game::new().unwrap();
        ob_game::test_isolation::exclusive();
        offscreen_window(&mut game, 1280, 960);
        game.pacing.clock = Some(0.0);
        new_career_dday(&mut game, true);
        let e = game
            .game_data
            .career
            .events
            .iter()
            .position(|e| e.unlock == dday::STAGE0_RACES[0])
            .expect("stage 0's first race");
        game.start_race(e, false, false).unwrap();
        let dt = 1.0 / 60.0;
        let (mut full, mut after_cut, mut pressed_again, mut fired) = (None, 0, None, false);
        for f in 0..60 * 40 {
            let tank = |game: &Game| game.sim.drive.as_ref().unwrap().state.nitrous;
            let cut = game.sim.scene.as_ref().is_none_or(|run| run.frame >= run.scene.marks[1] as f32);
            if cut {
                after_cut += 1;
            }
            // Held from frame 30; let go 30 frames into the countdown and
            // pressed again 10 frames later.
            let down = nitro && f >= 30 && !(30..40).contains(&after_cut);
            if down {
                game.platform.keys.insert(KeyCode::AltLeft);
            } else {
                game.platform.keys.remove(&KeyCode::AltLeft);
            }
            if after_cut == 40 && nitro {
                pressed_again = Some(f);
            }
            game.pacing.clock = game.pacing.clock.map(|c| c + f64::from(dt));
            let alpha = game.advance(dt).unwrap();
            game.draw_between(alpha).unwrap();
            let Mode::Race(r) = &game.mode else { panic!("left the race") };
            let t = tank(&game);
            if full.is_none() {
                full = t.map(|t| t.remaining());
            }
            let running = t.is_some_and(|t| t.running.is_some());
            if pressed_again.is_none() {
                assert!(!running, "nitro {nitro}: a shot at frame {f} (scene cut {cut}, {after_cut} frames past it)");
            } else {
                fired |= running;
            }
            if r.timing.clock >= 0.0 {
                break;
            }
        }
        game.platform.keys.clear();
        assert!(full.is_some_and(|t| t > 0.0), "Rachel's car has a tank");
        assert!(after_cut > 40, "the countdown ran ({after_cut} frames)");
        assert_eq!(fired, nitro, "a press in the countdown starts a shot");
    }
}

/// 0x606CC0 → 0x5EA540 (verified): the local player's finish ends a
/// running nitrous shot (0x5EA63E jumps to 0x592510 on the car's tank)
/// before the driving keys are removed (0x605C80), so a Nitrous key still
/// held over the line does not burn the rest of the tank. The first career
/// drag on the finished-career save's car, the key held from the green; the
/// race ends by a drop-out (status 9), which takes the same finish path.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn finishing_on_nitrous_ends_the_shot() {
    testkit::game();
    let mut game = Game::new().unwrap();
    load_finished_career(&mut game).unwrap();
    game.rng = ob_core::game_rng::GameRng(4);
    let event =
        game.game_data.career.stage_events(&game.game_data.root, 1).into_iter().find(|e| e.kind == career::EventKind::Drag).unwrap().index;
    game.start_race(event, false, false).unwrap();
    game.platform.keys.insert(KeyCode::Enter);
    game.key(KeyCode::Enter, &mut || {}).unwrap();
    game.platform.keys.remove(&KeyCode::Enter);
    game.platform.keys.insert(KeyCode::KeyW);
    let dt = 1.0 / 60.0;
    let mut at_finish = None;
    for _ in 0..60 * 30 {
        game.step_for(dt).unwrap();
        let Mode::Race(r) = &game.mode else { panic!("the race ended early") };
        if r.timing.clock < 0.5 {
            continue;
        }
        game.platform.keys.insert(KeyCode::AltLeft);
        let d = game.sim.drive.as_mut().unwrap();
        let tank = d.state.nitrous.expect("the finished-career car has nitrous");
        match at_finish {
            None if r.racers.me.finished.is_some() => {
                assert!(tank.running.is_none(), "the finish ended the shot: {tank:?}");
                assert!(tank.remaining() > 0.0, "nitrous left in the tank: {tank:?}");
                at_finish = Some((tank.remaining(), r.timing.clock));
            }
            None if tank.running.is_some_and(|t| t > 0.25) => d.state.totaled = true,
            None => {}
            Some((left, clock)) => {
                assert_eq!(tank.remaining(), left, "no shot after the finish: {tank:?}");
                if r.timing.clock > clock + 1.0 {
                    return;
                }
            }
        }
    }
    panic!("the run never got past its finish: {at_finish:?}");
}

/// A collected cash pickup's or engage tip's world icon goes at once, as in
/// the original (seen under Wine at 60 fps: the XEE_BANK bills and their
/// ground ring are drawn on one frame and gone on the next). Turning a
/// marker effect off (0x602230, from 0x605790 when its slot is empty or
/// 0x6054C0 when its spot moved) frees each emitter's particles with it
/// (0x494690: the particle groups whose owner +0x0C is the emitter), so
/// none of the 1 s icons or 2.5 s rings already spawned is left to fade.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn collected_world_icons_go_at_once() {
    testkit::game();
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("WORLD_ICONS_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    let home_z = game.sim.drive.as_ref().unwrap().state.position.z;
    let mid = |t: &career::Trigger| {
        if t.points > 0 {
            t.polygon[..t.points as usize].iter().copied().sum::<glam::Vec2>() / t.points as f32
        } else {
            (t.min + t.max) * 0.5
        }
    };
    let go = |g: &mut Game, at: glam::Vec2, secs: f32| {
        for _ in 0..(secs * 60.0).round() as usize {
            g.sim.drive.as_mut().unwrap().state.position = at.extend(home_z);
            g.advance_for_each(1.0 / 60.0, |g, dt| {
                g.particle_effects(dt, &crate::sim::TickSettings::take(&g.settings.custom));
                Ok(())
            })
            .unwrap();
        }
    };
    // The live particles of one marker effect's group.
    let alive = |g: &Game, name: &str| {
        let d = g.sim.drive.as_ref().unwrap();
        let group = d.world.emitters.group(ob_formats::formats::hash::bin_hash(name));
        g.sim.view.as_ref().unwrap().effects.system.particles.iter().filter(|p| group.contains(&(p.description as usize))).count()
    };
    let (t, b) = {
        let p = game.profile.as_ref().unwrap();
        game.sim.route_triggers
            .banks()
            .find_map(|t| {
                game.game_data.career.banks.iter().find(|b| b.trigger == t.name).filter(|b| p.bank_open(&game.game_data.career, b)).map(|b| (*t, *b))
            })
            .expect("an open cash pickup")
    };
    go(&mut game, mid(&t) + glam::Vec2::new(20.0, 0.0), 1.5);
    let before = alive(&game, "XEE_BANK");
    assert!(before > 0, "the pickup's icon and rings are up 20 m away");
    let cash = game.profile.as_ref().unwrap().cash;
    go(&mut game, mid(&t), 1.0 / 60.0);
    assert_eq!(game.profile.as_ref().unwrap().cash, cash + b.cash as u32, "the pickup paid");
    assert_eq!(alive(&game, "XEE_BANK"), 0, "its {before} particles went with the effect in the same update");
    // An engage tip: its icon goes when the world runs again after its SMS.
    let t = {
        let p = game.profile.as_ref().unwrap();
        *game.sim.route_triggers.tips().find(|t| p.tip_pending(&game.game_data.career, t.name)).expect("an unsent engage tip")
    };
    go(&mut game, mid(&t) + glam::Vec2::new(20.0, 0.0), 1.5);
    assert!(alive(&game, "XEE_GAME_TIP") > 0, "the tip's icon is up 20 m away");
    go(&mut game, mid(&t), 1.0 / 60.0);
    assert!(!game.profile.as_ref().unwrap().tip_pending(&game.game_data.career, t.name), "the tip's SMS came");
    game.mode = Mode::Explore;
    go(&mut game, mid(&t), 1.0 / 60.0);
    assert_eq!(alive(&game, "XEE_GAME_TIP"), 0, "the tip's particles went with the effect");
}

/// The player's car under a race's start scene camera is drawn whatever
/// the player's own view (as in the original, observed under Wine: in the
/// bumper view the car is in every shot of the scene; in the hood view,
/// Look Back tapped through the scene, it never blinks). The first intro
/// race (stage 0's first circuit in Rachel's 350Z), driven as the window
/// does at 30, 60, 120, 144 and 240 fps and at an uneven uncapped rate: in
/// the bumper view with no key, and in the hood view with Look Back and
/// the nitrous key tapped from the scene's second 0.5 on. While the scene's
/// camera is the view the car is never left out (`player_car_hidden`, the
/// draw's test); after the cut the view's own rule applies again (the
/// bumper view leaves the car out, as before). Needs a GPU.
#[test]
#[ignore = "requires original assets, a GPU and isolated XDG homes"]
fn race_start_scene_draws_the_player_car_in_every_view() {
    let (w, h) = (320u32, 240u32);
    let uncapped = [1.0 / 300.0, 1.0 / 90.0, 1.0 / 165.0, 1.0 / 240.0, 1.0 / 120.0];
    let rates: [(&str, &[f32]); 6] = [
        ("30", &[1.0 / 30.0]),
        ("60", &[1.0 / 60.0]),
        ("120", &[1.0 / 120.0]),
        ("144", &[1.0 / 144.0]),
        ("240", &[1.0 / 240.0]),
        ("uncapped", &uncapped),
    ];
    // (camera setting: 0 bumper, 1 hood; keys tapped)
    for (camera, keys) in [(0u8, &[][..]), (1, &[KeyCode::KeyB, KeyCode::AltLeft][..])] {
        for (rate, dts) in rates {
            let mut game = Game::new().unwrap();
            ob_game::test_isolation::exclusive();
            offscreen_window(&mut game, w, h);
            game.settings.players[0].camera = camera;
            game.pacing.clock = Some(0.0);
            new_career_dday(&mut game, true);
            let e = game
                .game_data
                .career
                .events
                .iter()
                .position(|e| e.unlock == dday::STAGE0_RACES[0])
                .expect("stage 0's first race");
            game.start_race(e, false, false).unwrap();
            let (mut scene_frames, mut checked, mut after_cut) = (0, 0, 0);
            let mut hidden_after_cut = false;
            let mut t = 0.0f32;
            for f in 0..60 * 60 {
                let dt = dts[f % dts.len()];
                t += dt;
                // From the scene's second 0.5 on, each key down 0.25 s of
                // every 0.5 s (the keys in turn).
                let phase = (t / 0.25) as usize;
                for (i, k) in keys.iter().enumerate() {
                    if t >= 0.5 && phase % 2 == 0 && (phase / 2) % keys.len() == i {
                        game.platform.keys.insert(*k);
                    } else {
                        game.platform.keys.remove(k);
                    }
                }
                game.pacing.clock = game.pacing.clock.map(|c| c + f64::from(dt));
                let alpha = game.advance(dt).unwrap();
                game.draw_between(alpha).unwrap();
                let Mode::Race(r) = &game.mode else { panic!("left the race") };
                let clock = r.timing.clock;
                let in_scene = game.sim.scene.as_ref().is_some_and(|run| run.camera_holds_view());
                // Past the scene's first half second (its own shots).
                let shot = game.sim.scene.as_ref().is_some_and(|run| run.frame >= 15.0);
                let hidden = player_car_hidden(&game.mode, game.sim.drive.as_ref().unwrap(), game.sim.scene.as_ref());
                if in_scene {
                    scene_frames += 1;
                    assert!(
                        !hidden,
                        "camera {camera} at {rate} fps: the player's car left out under the scene's camera (frame {f})"
                    );
                    if shot {
                        checked += 1;
                    }
                } else if clock < 0.0 {
                    after_cut += 1;
                    hidden_after_cut |= hidden;
                }
                if clock >= 0.0 {
                    break;
                }
            }
            game.platform.keys.clear();
            eprintln!(
                "camera {camera} at {rate}: {scene_frames} scene frames ({checked} past its first half second), {after_cut} after the cut, left out there {hidden_after_cut}"
            );
            assert!(checked >= 10, "camera {camera} at {rate} fps: the scene ran ({scene_frames} frames)");
            assert!(after_cut > 0, "camera {camera} at {rate} fps: the countdown ran");
            if camera == 0 {
                assert!(hidden_after_cut, "the bumper view leaves the car out once the chase camera is the view");
            }
        }
    }
}

/// In the background (Pause, the native default): with the window not
/// focused or hidden the window loop draws no frame, so no tick runs; the
/// sound is held and the held keys are let go at once. Back in focus the
/// time away is dropped and the ticks go on. Keep running and Draw less
/// never pause.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn focus_loss_pauses_and_resumes() {
    testkit::game();
    // The background setting and the forced Keep running are process-wide:
    // another test's Enhancements reset (its extras' background) would
    // pause this one's Keep running ticks (`test_isolation`).
    ob_game::test_isolation::exclusive();
    let mut game = Game::new().unwrap();
    let mut p = Profile::new("FOCUS");
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(p);
    game.mode = game.world_map();
    game.audio = Some(game.new_audio(ob_audio::audio::mixer::Mixer::offline(44100)));
    let extras = |background: u8| ob_settings::extras::Extras { background, ..Default::default() }.apply();
    extras(ob_settings::extras::BACKGROUND_PAUSE);
    // The window loop's turn (`about_to_wait`): a frame only when not paused.
    let turn = |game: &mut Game| {
        if !game.background_pause() {
            game.advance(1.0 / 60.0).unwrap();
        }
    };
    for _ in 0..30 {
        turn(&mut game);
    }
    let t = game.pacing.clocks.tick;
    let held = |game: &Game| game.audio.as_ref().unwrap().mixer.is_held();
    assert!(!held(&game));
    // W held, then the focus goes.
    game.input_at(t, InputEvent::press(KeyCode::KeyW));
    turn(&mut game);
    assert!(game.platform.keys.contains(&KeyCode::KeyW));
    let t = game.pacing.clocks.tick;
    game.pacing.focused = false;
    for _ in 0..120 {
        turn(&mut game);
    }
    assert_eq!(game.pacing.clocks.tick, t, "no tick while paused");
    assert!(held(&game), "the sound is held");
    assert!(game.platform.keys.is_empty(), "the held keys are let go at once");
    let mut out = Vec::new();
    game.audio.as_ref().unwrap().mixer.pump(512, &mut out);
    assert!(out.iter().all(|&x| x == 0.0), "silence while held");
    // Hidden but focused (minimised): paused too.
    game.pacing.focused = true;
    game.pacing.occluded = true;
    turn(&mut game);
    assert_eq!(game.pacing.clocks.tick, t);
    // Back: the time away is dropped (the next frame starts now).
    game.pacing.last -= std::time::Duration::from_secs(5);
    game.pacing.occluded = false;
    assert!(!game.background_pause());
    assert!(!held(&game), "the sound goes on");
    assert!(game.pacing.last.elapsed() < std::time::Duration::from_secs(1), "the time away dropped");
    for _ in 0..6 {
        turn(&mut game);
    }
    assert_eq!(game.pacing.clocks.tick, t + 6, "the ticks go on at their rate");
    // Keep running and Draw less: the focus loss changes nothing.
    for mode in [ob_settings::extras::BACKGROUND_KEEP_RUNNING, ob_settings::extras::BACKGROUND_DRAW_LESS] {
        extras(mode);
        game.pacing.focused = false;
        let t = game.pacing.clocks.tick;
        for _ in 0..6 {
            turn(&mut game);
        }
        assert_eq!(game.pacing.clocks.tick, t + 6, "{mode}");
        assert!(!held(&game));
        game.pacing.focused = true;
    }
    // Forced Keep running (test and scripted runs) whatever the setting.
    extras(ob_settings::extras::BACKGROUND_PAUSE);
    ob_settings::extras::force_keep_running(true);
    game.pacing.focused = false;
    assert!(!game.background_pause());
    ob_settings::extras::force_keep_running(false);
    game.pacing.focused = true;
    assert!(!game.background_pause());
}

/// Alt-Tab away and back: the Alt release went to another window, so the
/// game must not keep Alt as held. Enter after the focus came back, and a
/// controller's Start / Select / A in a menu (which press Enter there),
/// never toggle the Screen Mode; Alt+Enter with the system's Alt still does.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn alt_tab_leaves_no_alt_held_for_enter() {
    testkit::game();
    use ob_pad::pad::host::Btn;
    let mut game = Game::new().unwrap();
    let mut p = Profile::new("ALT_TAB");
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(p);
    game.mode = game.world_map();
    let start = game.settings.fullscreen;
    let step = |game: &mut Game, events: &[InputEvent]| {
        let t = game.pacing.clocks.tick;
        for e in events {
            game.input_at(t, e.clone());
        }
        game.advance(1.0 / 60.0).unwrap();
    };
    // Alt-Tab: Alt pressed here, the focus lost, Alt (and Tab) let go in
    // the other window, the focus back.
    step(&mut game, &[InputEvent::press(KeyCode::AltLeft), InputEvent::Alt(true), InputEvent::Focus(false)]);
    step(&mut game, &[InputEvent::Focus(true)]);
    assert!(!game.platform.alt && game.platform.keys.is_empty(), "the focus let every key go");
    step(&mut game, &[InputEvent::press(KeyCode::Enter), InputEvent::KeyUp(KeyCode::Enter)]);
    assert_eq!(game.settings.fullscreen, start, "Enter after Alt-Tab is Enter");
    // A controller's buttons that press Enter on the menus, even with Alt
    // held on the keyboard: never the Screen Mode.
    game.mode = game.world_map();
    step(&mut game, &[InputEvent::press(KeyCode::AltLeft), InputEvent::Alt(true)]);
    game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
    step(&mut game, &[]);
    for b in [Btn::Start, Btn::Select, Btn::South] {
        game.platform.pads.devices[0].inputs.buttons[b as usize] = true;
        step(&mut game, &[]);
        game.platform.pads.devices[0].inputs.buttons[b as usize] = false;
        step(&mut game, &[]);
        assert_eq!(game.settings.fullscreen, start, "{b:?} with Alt held is not Alt+Enter");
        game.mode = game.world_map();
    }
    // The keyboard's Alt+Enter still toggles it.
    step(&mut game, &[InputEvent::press(KeyCode::Enter), InputEvent::KeyUp(KeyCode::Enter)]);
    assert_eq!(game.settings.fullscreen, !start, "Alt+Enter toggles the Screen Mode");
}

/// UI_Paint in a slot on a finish with no paints to list (a stage-1
/// career's Metallic: every metallic paint still locked, the lock shown):
/// Accept does nothing, as in the original (0x563420 on 0x406415E3 in a
/// slot: the swatch list +0x158 empty → return before the sound and the
/// question, 0x563707..0x563715). It used to index the empty list and end
/// the game.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn paint_accept_on_a_locked_finish_does_nothing() {
    testkit::game();
    let mut game = Game::new().unwrap();
    let mut p = Profile::new("Tess");
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(p);
    game.settings.autosave = false;
    game.shop.visit = game.game_data.career.shops.iter().find(|s| s.name == "CC_GRAPHICS").map(|s| s.hash);
    assert!(game.shop.visit.is_some(), "CC_GRAPHICS in the career data");
    game.mode = game.icon_menu(MenuKind::Graphics);
    game.update(1.0 / 60.0).unwrap();
    game.act(Action::Paint, MenuKind::Graphics).unwrap();
    game.update(1.0 / 60.0).unwrap();
    // Base Paint: into its swatches.
    game.menu_key(Key::Accept).unwrap();
    game.update(1.0 / 60.0).unwrap();
    let paint = |g: &Game| match &g.mode {
        Mode::Menu(Menu::Paint(p)) => Some((p.finish, p.swatches.len(), p.selected)),
        _ => None,
    };
    let (_, n, selected) = paint(&game).expect("UI_Paint");
    assert!(n > 0 && selected.is_some(), "Base Paint's swatches: {n}, {selected:?}");
    // The triggers to a finish without a paint the career lists.
    let mut empty = false;
    for _ in 0..3 {
        game.menu_key(Key::RTrigger).unwrap();
        game.update(1.0 / 60.0).unwrap();
        if paint(&game).is_some_and(|(_, n, s)| n == 0 && s.is_some()) {
            empty = true;
            break;
        }
    }
    assert!(empty, "a stage-1 career has a finish with every paint locked");
    let before = paint(&game);
    game.menu_key(Key::Accept).unwrap();
    game.update(1.0 / 60.0).unwrap();
    assert_eq!(paint(&game), before, "Accept on no paints: the same screen, no question");
    // The highlight hides with no paints (0x55D28F: 0x9BA6D658 off).
    let Mode::Menu(Menu::Paint(p)) = &game.mode else { unreachable!() };
    assert_eq!(p.highlighted(), None, "no swatch highlighted");
    // Back to a finish with paints: Accept asks again.
    for _ in 0..3 {
        game.menu_key(Key::RTrigger).unwrap();
        game.update(1.0 / 60.0).unwrap();
        if paint(&game).is_some_and(|(_, n, _)| n > 0) {
            break;
        }
    }
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(&game.mode, Mode::Menu(Menu::Dialog(..))), "a listed paint asks to add it");
}

/// A bad stored value never stops the start: a profile whose Base Paint
/// (slot 0x3F) is a paint the career has not unlocked yet, or no paint the
/// car has at all, and an options file of garbage lines. The game starts
/// on it, draws the main menu, resumes the career into the garage and
/// opens the paint shop, every key on the way.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn bad_stored_paint_or_options_never_stop_the_start() {
    testkit::game();
    let locked = {
        let mut game = Game::new().unwrap();
        let mut p = Profile::new("Tess");
        p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
        game.profile = Some(p);
        let listed: Vec<u32> = game.slot_parts(0x3F, false).iter().map(|p| p.hash).collect();
        let car = game.profile.as_ref().unwrap().car.clone();
        game.game_data
            .parts
            .parts_for(&car, 0x3F)
            .into_iter()
            .find(|p| game.game_data.parts.attribute(p, 0xEBB0_3E66) == Some(screens::METAL) && !listed.contains(&p.hash))
            .map(|p| p.hash)
            .expect("a metallic paint a stage-1 career has not unlocked")
    };
    for (what, paint) in [("a locked paint", locked), ("no paint of the car", 0xDEAD_BEEF)] {
        ob_menus::frontend::profiles::clear_current();
        {
            let mut game = Game::new().unwrap();
            let mut p = Profile::new("Tess");
            p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
            p.installed.insert(0x3F, paint);
            p.owned.insert((0x3F, paint));
            game.settings.autosave = false;
            p.save().unwrap();
        }
        let options = ob_menus::frontend::options::Settings::path();
        std::fs::create_dir_all(options.parent().unwrap()).unwrap();
        std::fs::write(
            &options,
            "resolution 0 0\naspect 99\nenh.car_reflection 4294967295\nenh.ssao -7\ncustom.3 banana\n\u{0}\u{1}\nkeys.accept nothing\n",
        )
        .unwrap();
        ob_menus::frontend::profiles::clear_current();
        let mut game = Game::new().unwrap();
        assert!(game.profile.is_some(), "{what}: the profile loads at the start");
        assert_eq!(game.profile.as_ref().unwrap().installed.get(&0x3F), Some(&paint), "{what}: the save as it is");
        let frame = |game: &mut Game| {
            game.pacing.clock = game.pacing.clock.map(|c| c + 1.0 / 60.0);
            game.step_for(1.0 / 60.0).unwrap();
            game.draw().unwrap();
        };
        for _ in 0..30 {
            frame(&mut game);
        }
        game.act(Action::ResumeCareer, MenuKind::Main).unwrap();
        for _ in 0..30 {
            frame(&mut game);
        }
        game.shop.visit = game.game_data.career.shops.iter().find(|s| s.name == "CC_GRAPHICS").map(|s| s.hash);
        game.mode = game.icon_menu(MenuKind::Graphics);
        frame(&mut game);
        game.act(Action::Paint, MenuKind::Graphics).unwrap();
        for k in [Key::Accept, Key::RTrigger, Key::Accept, Key::RTrigger, Key::Accept, Key::Back, Key::Back] {
            game.menu_key(k).unwrap();
            frame(&mut game);
        }
    }
}

/// #240: in the bumper view the player's car is left out with its shadow
/// and neon (0x6316E0 skips the view's car at 0x63179C before both draws,
/// the car list's test 0x60D584); the hood view keeps all three. The
/// draw's one test (`view_leaves_out_player`) decides the body, the
/// shadow / neon list and the effects; checked after the race's start
/// scene, whose camera always shows the car.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn bumper_view_leaves_out_the_players_shadow_and_neon_hood_view_keeps_them() {
    testkit::game();
    for (camera, left_out) in [(0u8, true), (1, false)] {
        let mut game = super::rivals_ahead::career_at(0, 0);
        game.settings.players[0].camera = camera;
        let e = game.game_data.career.events.iter().position(|e| e.unlock == dday::STAGE0_RACES[0]).unwrap();
        game.start_race(e, false, false).unwrap();
        let mut seen = false;
        for _ in 0..60 * 30 {
            game.step_for(1.0 / 60.0).unwrap();
            if game.sim.scene.as_ref().is_some_and(|r| r.camera_holds_view()) {
                continue;
            }
            let d = game.sim.drive.as_ref().unwrap();
            assert_eq!(
                view_leaves_out_player(&game.mode, d, game.sim.scene.as_ref(), false),
                left_out,
                "camera {camera}: the player's car, shadow and neon"
            );
            assert!(!view_leaves_out_player(&game.mode, d, game.sim.scene.as_ref(), true), "photo mode shows the car");
            seen = true;
            break;
        }
        assert!(seen, "camera {camera}: the start scene ended");
    }
}

/// #321: under a cover zone the original keeps the road as wet as in the
/// open: 0x61F130 steps the amount (+0x1F0, the rain map at the camera)
/// and the wetness (+0x5098 / +0x509C, which sizes the road reflection's
/// flares) with no cover test, and 0x61E710's cover flags (+0x1E4 /
/// +0x1E8) only hide the falling drops near the car and the lens drops.
/// Read from the original at a fixed 1/60 s frame, eight seconds after
/// the clock was set (free roam, the finished career): the Observatory
/// tunnel (inside and at its mouth), the covered lot under the elevated
/// line in Coal Harbor and an open street. The clone gives the same
/// amount, wetness and flags at the same places and clocks. (Wet Roads
/// keeps the road dry there by its own test of the zones,
/// `wet_roads_stay_dry_under_the_cover_zones`.)
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
#[cfg_attr(not(ob_private), ignore = "needs OB_PRIVATE (private captures and saves)")]
fn the_road_stays_wet_under_cover_as_in_the_original() {
    testkit::game();
    // (place, x, y, z, heading°, clock) → (amount, wetness, +0x1E4, +0x1E8) as read back.
    let spots = [
        ("tunnel", Vec3::new(-1701.3, 2205.0, 211.2), 90.0f32, 210.15f32, (0.80f32, 1.0f32, true, true)),
        ("tunnel mouth", Vec3::new(-1701.3, 2130.0, 203.8), 90.0, 208.88, (0.80, 1.0, false, false)),
        ("covered lot", Vec3::new(136.7, -839.0, 18.1), 90.0, 211.95, (0.70, 1.0, true, true)),
        ("street", Vec3::new(-237.3, 79.8, 8.0), 90.0, 216.61, (0.70, 1.0, false, false)),
    ];
    let mut game = Game::new().unwrap();
    let save = ob_formats::formats::native_save::NativeSave::parse(&testkit::private("tests/fixtures/native_saves/career_complete.sav")).unwrap();
    game.profile = Some(Profile::from_native(&save, career::NativeContext::get().unwrap()));
    let mut films = Vec::new();
    for (name, at, heading, clock, (amount, wet, cover, ahead)) in spots {
        game.explore(Some((at, heading.to_radians()))).unwrap();
        let d = game.sim.drive.as_mut().unwrap();
        d.clock = clock - 8.0;
        ob_sim::weather::set_clock(&d.world, d.clock);
        for _ in 0..8 * 60 {
            game.step_for(1.0 / 60.0).unwrap();
        }
        let w = &game.sim.drive.as_ref().unwrap().weather;
        let got = (w.amount, w.wet, w.under_cover, w.cover_ahead);
        eprintln!("{name}: {got:?}, road wetness {}", w.road_wet);
        assert!((w.amount - amount).abs() < 0.002 && (w.wet - wet).abs() < 0.002, "{name}: amount, wetness {got:?}");
        assert_eq!((w.under_cover, w.cover_ahead), (cover, ahead), "{name}: the cover flags");
        assert!(w.road_wet > 0.99, "{name}: Wet Roads' road wetness {}", w.road_wet);
        let film = ob_render::render::enh::materials::world::wetness::Wetness::of(w.amount, w.road_wet).film;
        films.push((name, w.amount, film));
    }
    // The same rain gives the same film, covered or not.
    for &(name, amount, film) in &films {
        for &(other, a, f) in &films {
            if (a - amount).abs() < 0.002 {
                assert!((f - film).abs() < 0.01, "{name} {film} vs {other} {f}");
            }
        }
    }
}

/// #239: a race on another region's track keeps the rain out under that
/// track's own cover zones (the Stadium's covered drift lots, L4RC kind 5;
/// the speedways' garages, L4RG kind 6), which the track loader reads
/// from its Paths<track>.bin (0x57F46A); the clone read free roam's (L4RA)
/// for every track, so nothing there was covered.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_race_keeps_the_rain_out_under_its_own_tracks_roofs() {
    testkit::game();
    for (region, kind) in [("L4RC", 5), ("L4RG", 6)] {
        let mut game = super::rivals_ahead::career_at(5, 0);
        let career = &game.game_data.career;
        let e = career
            .events
            .iter()
            .position(|e| career.tracks.get(&e.round_track(0)).is_some_and(|t| t.region == region))
            .unwrap_or_else(|| panic!("an event in {region}"));
        game.start_race(e, false, false).unwrap();
        let zones = ob_menus::frontend::career::RouteTriggers::load_kind_in(&game.game_data.root, region, kind);
        let roof = zones.first().unwrap_or_else(|| panic!("{region}: a kind-{kind} zone"));
        let under = ((roof.min + roof.max) * 0.5).extend(roof.position.z - 1.0);
        let weather = &game.sim.drive.as_ref().unwrap().weather;
        let inside: Vec<bool> = zones.iter().map(|t| weather.covered_at(((t.min + t.max) * 0.5).extend(t.position.z - 1.0))).collect();
        assert!(weather.covered_at(under), "{region}: under its first roof ({inside:?})");
        assert!(!weather.covered_at(under.truncate().extend(roof.position.z + 1.0)), "{region}: above the roof");
    }
}

/// #239: a cover zone with more than eight points (L4RA has one of 14) is
/// its polygon, not its box: 0x5D9C00 hands the record's point count
/// (+0x40) to 0x43D890 as it is. Read from the original with the car put
/// there: +0x1E4 is 0 at the first place (in the box, outside the
/// polygon) and 1 at the second (inside it).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_cover_zone_with_many_points_is_its_polygon() {
    testkit::game();
    let mut game = Game::new().unwrap();
    game.explore(None).unwrap();
    let weather = &game.sim.drive.as_ref().unwrap().weather;
    assert!(weather.covers().any(|t| t.points == 14), "the zone of 14 points");
    assert!(!weather.covered_at(Vec3::new(-1180.0, -866.0, 18.0)));
    assert!(weather.covered_at(Vec3::new(-1100.0, -850.0, 18.0)));
}

/// #239: Wet Roads keeps the road dry under the game's cover zones (the
/// original's road looks the same in the rain there as on a dry night): the
/// casino's canopy by the fountains and the Observatory tunnel are covered,
/// the street and the road before the tunnel are not.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn wet_roads_stay_dry_under_the_cover_zones() {
    use ob_render::render::enh::materials::world::cover;
    testkit::game();
    let mut game = Game::new().unwrap();
    game.explore(None).unwrap();
    let weather = &game.sim.drive.as_ref().unwrap().weather;
    for (name, at, share) in [
        ("casino", Vec3::new(-407.4, -526.3, 19.3), 1.0),
        ("tunnel", Vec3::new(-1701.0, 2205.0, 210.8), 1.0),
        ("before the tunnel", Vec3::new(-1701.0, 2152.0, 205.8), 0.0),
        ("street", Vec3::new(-237.2, 81.0, 7.9), 0.0),
    ] {
        assert_eq!(cover::share(weather.covers(), at), share, "{name}");
    }
}

/// #240 (0.6.1): the bumper view's hidden player car still drew its neon
/// tubes (the yellow outline at the bottom of the screen) in free roam: the
/// tubes' glow list (`glow_quads`) did not take the view's test. In free
/// roam and in a race, standing and moving, the bumper view's glow list
/// carries no neon tube of the player's car, the hood view's does.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn bumper_view_draws_no_neon_tubes_of_the_players_car_in_every_mode() {
    use crate::render::frame::cars::{CarSet, DrawnCars, TrafficSet};
    testkit::game();
    let tube_quads = |game: &mut Game, moving: bool, what: &str| -> (bool, usize) {
        let d = game.sim.drive.as_mut().unwrap();
        d.car.neon = ob_assets::shadow::Neon { base: [255, 255, 0, 255], delta: [0; 4], lit: true };
        d.car.neon_tubes = vec![[Vec3::new(-0.9, 1.9, 0.2), Vec3::new(0.9, 1.9, 0.2)]];
        if moving {
            d.state.velocity = d.state.forward() * 20.0;
        }
        let d = game.sim.drive.as_ref().unwrap();
        let hidden = view_leaves_out_player(&game.mode, d, game.sim.scene.as_ref(), false);
        let poses = crate::render::snapshot::FramePoses::live(Some(d), game.sim.view.as_ref());
        let cars = DrawnCars::of_parts(
            &game.mode,
            game.sim.paused_race.as_ref(),
            game.sim.traffic.as_ref(),
            game.sim.encounters.as_ref(),
            game.sim.scene.as_ref(),
            &poses,
            CarSet { paused_race: false, traffic: TrafficSet::Live },
        );
        let opts = ob_render::render::RenderOptions::default();
        let with = |hide: bool| {
            crate::render::native::glows::glow_quads(
                d, game.sim.view.as_ref().unwrap(), &d.camera, cars.poses, cars.race, cars.encounters, cars.traffic, 16.0 / 9.0, 1.0, None, &opts, 0, hide,
            )
            .len()
        };
        let (shown, hid) = (with(false), with(true));
        assert!(shown > hid, "{what}: the test car's tubes are in the list ({shown} vs {hid})");
        (hidden, if hidden { hid } else { shown })
    };
    for camera in [0u8, 1] {
        let left_out = camera == 0;
        for moving in [false, true] {
            let what = format!("free roam, camera {camera}, moving {moving}");
            let mut game = super::rivals_ahead::career_at(0, 0);
            game.settings.players[0].camera = camera;
            {
                let d = game.sim.drive.as_mut().unwrap();
                d.chase = ChaseCamera::new(&d.car, VIEW_ORDER[camera as usize]);
            }
            game.advance_for(0.5).unwrap();
            let (hidden, _) = tube_quads(&mut game, moving, &what);
            assert_eq!(hidden, left_out, "{what}");

            let what = format!("race, camera {camera}, moving {moving}");
            let mut game = super::rivals_ahead::career_at(0, 0);
            game.settings.players[0].camera = camera;
            let e = game.game_data.career.events.iter().position(|e| e.unlock == dday::STAGE0_RACES[0]).unwrap();
            game.start_race(e, false, false).unwrap();
            let mut seen = false;
            for _ in 0..60 * 30 {
                game.step_for(1.0 / 60.0).unwrap();
                if game.sim.scene.as_ref().is_some_and(|r| r.camera_holds_view()) {
                    continue;
                }
                let (hidden, _) = tube_quads(&mut game, moving, &what);
                assert_eq!(hidden, left_out, "{what}");
                seen = true;
                break;
            }
            assert!(seen, "{what}: the start scene ended");
        }
    }
}

/// Far traffic in Original graphics is a car, not only its lights. The
/// frame draws traffic with the front-end LOD table, so past ~110 m (size
/// < 10) a traffic car is at LOD D; the traffic models list `_BODY_D` but
/// ship no such solid, and the original's model builder (0x634810) then
/// gives LOD D the C body. Every free-roam traffic car seen from 130 m
/// with the chase camera's lens: LOD D, and its body drawn there.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn far_traffic_draws_its_body_in_original_graphics() {
    let mut game = super::rivals_ahead::career_at(0, 0);
    game.advance_for(5.0).unwrap();
    // Original: no pop-free detail, native car detail distance.
    let opts = ob_render::render::RenderOptions { car_detail: 1.0, ..Default::default() };
    let fov = game.sim.drive.as_ref().unwrap().camera.game_fov;
    assert!(fov.is_some(), "the chase camera's lens");
    let t = game.sim.traffic.as_ref().expect("free-roam traffic");
    let cars: Vec<_> = t.cars.iter().filter(|c| c.lane.is_some()).collect();
    assert!(!cars.is_empty(), "no traffic car placed");
    for c in cars {
        let at = c.state.position;
        let mut camera = ob_render::render::camera::Camera::look_at(
            at + Vec3::new(130.0, 0.0, 2.0),
            at,
            Vec3::Z,
            50f32.to_radians(),
        );
        camera.game_fov = fov;
        let lod = car_lod(&camera, &game.settings, at, crate::render::frame::cars::DrawnKind::Traffic.lod(), &opts);
        assert_eq!(lod, Some(3), "{}: LOD at 130 m", c.car.name);
        let body = c.car.parts.iter().filter(|p| !p.is_wheel && p.lods.is_none_or(|m| m & 0b1000 != 0)).count();
        assert!(body > 0, "{}: nothing but its lights drawn at LOD D", c.car.name);
    }
}

/// #1076, the second report: Enhanced Reflections on a city street before a ramp down (L4RA, the car at
/// (-1012, 472) looking 315 degrees, the road 11 m lower 90 m ahead). The capture's mirror stays at the
/// road under the car, so the road around the car keeps the capture's own pixel (0.16.0 lowered it to
/// the road ahead, and the near road showed distant scenery smeared over it); its clip follows the
/// road down, so the walls standing on the lower road stay in the capture.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn reflection_plane_stays_at_the_car_before_a_ramp_down() {
    let root = testkit::game_root();
    let world = World::load(&root, "L4RA").unwrap();
    let (x, y) = (-1012.0f32, 472.0f32);
    let ground = world.road_height_below(glam::Vec3::new(x, y, 400.0)).expect("the street");
    let h = 315f32.to_radians();
    let forward = glam::Vec3::new(h.cos(), h.sin(), -0.2);
    let plane = ob_render::render::RoadPlane::along(glam::Vec3::new(x, y, ground + 1.0), ground, forward, |p| world.road_height_below(p));
    assert_eq!(plane.height, ground, "the mirror at the road under the car");
    let profile = plane.profile.expect("a profile along the street");
    let lowest = profile.heights[..profile.count].iter().copied().fold(ground, f32::min);
    assert!(ground - lowest > 5.0, "the road drops ahead: {profile:?}");
    // Near the car the clip is the plane; on the lower road ahead half a metre below that road.
    let at = |s: f32| glam::Vec2::new(x, y) + glam::Vec2::new(h.cos(), h.sin()) * s;
    assert_eq!(plane.clip_height(at(2.0)), ground);
    let far = at(85.0);
    let road = profile.height_at(far);
    assert!(road < ground - 5.0 && (plane.clip_height(far) - (road - 0.5)).abs() < 1e-3, "{road} {}", plane.clip_height(far));
}

/// #1076, the second report: the retaining wall beside the same ramp is part of a terrain piece the native road
/// reflection leaves out (flag 0x0400). Enhanced Reflections' planar capture takes it, so the building behind the
/// wall no longer shows on the wet road through it; the native reflection still leaves it out.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_ramp_wall_is_in_the_planar_capture_only() {
    use ob_render::render::WorldView;
    let world = World::load(&testkit::game_root(), "L4RA").unwrap();
    let wall = world
        .placements
        .iter()
        .find(|p| world.solids[p.solid].name == "TRN_UC_TERRAIN_NR_CHOP_C10_QS")
        .expect("the terrain piece with the ramp's wall");
    assert_eq!(wall.flags, 0x0560);
    // Its top stands well over the ramp (8.5 to 20 m).
    let solid = &world.solids[wall.solid];
    let top = solid.vertices.iter().map(|v| wall.transform.transform_point3(v.position.into()).z).fold(f32::MIN, f32::max);
    assert!(top > 28.0, "{top}");
    assert!(WorldView::RoadReflection.culls(wall.flags, false));
    assert!(!WorldView::PlanarRoadReflection.culls(wall.flags, false));
}
