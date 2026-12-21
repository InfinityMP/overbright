//! docs/original/uncapped-fps.md, "Enhancement effects on ticks": the
//! tick-stepped enhancement effects (LOD Fade's per-instance fades, the
//! lamps' section fades and shadow layers, the Next-Gen water's basins,
//! the traced scene's car cache) hold the same state at equal ticks
//! whatever the display rate. A real free roam (the player's game files),
//! driven by a held key keyed on the tick, drawn offscreen at 30, 60, 120
//! and 200 Hz and uncapped (uneven 1–4 ms frames).
use super::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

/// The enhancements whose state steps on ticks (World Detail Ultra's
/// keep-loaded makes LOD Fade's section cross-fades and the lamps' fades
/// run; Next-Gen water; Dynamic Lamps with High lamp shadows; probes).
const ROWS: &str = "enh.lod_fade 1;enh.keep_loaded 1;enh.detail_distance 200;enh.dynamic_lamps 1;enh.lamp_shadows 2;enh.water 3;enh.light_probes 1";

pub(super) fn offscreen_window(game: &mut Game, width: u32, height: u32) {
    let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
    let format = wgpu::TextureFormat::Bgra8Unorm;
    let offscreen = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tick effects test target"),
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

/// One run: free roam with the rows on, the throttle held from the first
/// tick, `ticks` ticks drawn at `hz` (0: uncapped); per tick a frame stepped to,
/// the effects' digest after that frame.
fn run(hz: f32, ticks: u64) -> std::collections::BTreeMap<u64, (u64, u64)> {
    run_with(hz, ticks, 0, true).into_iter().map(|(t, (w, water, _))| (t, (w, water))).collect()
}

/// As [`run`], with each probe read-back seen pending at its first `busy`
/// checks (`probes::set_read_back_busy`: a busy GPU); per tick also the
/// light probes' published field (a digest of its baked cubes). `trails`
/// off: the Light Trails switch (custom 8) off, so no light-trail frame is
/// drawn between the ticks of one 30 Hz frame (`render::streak`): that
/// frame then steps both of its ticks itself.
fn run_with(hz: f32, ticks: u64, busy: u32, trails: bool) -> std::collections::BTreeMap<u64, (u64, u64, u64)> {
    ob_render::render::probes::set_read_back_busy(busy);
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("TICK_EFFECTS_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    for line in ROWS.split(';') {
        let (k, v) = line.split_once(' ').unwrap();
        game.settings.enh.parse(k, v);
    }
    if !trails {
        game.settings.custom[8] = 0;
    }
    game.settings.apply_enhancements();
    game.explore(None).unwrap();
    offscreen_window(&mut game, 320, 240);
    // The car put on its way before each tick (the same at every rate),
    // the frames drawn as each ends (`ticks::Frames`: one tick a call).
    let start = game.pacing.clocks.tick;
    let mut frames = crate::dev::ticks::Frames::new(hz);
    let mut out = std::collections::BTreeMap::new();
    let mut seen = start;
    let (p0, dir) = {
        let d = game.sim.drive.as_ref().unwrap();
        (d.state.position, d.state.orientation * Vec3::X)
    };
    while game.pacing.clocks.tick < start + ticks {
        // Carried along the car's heading, 25 m/s (wherever the free roam
        // starts it; the chase camera follows).
        let k = (game.pacing.clocks.tick - start) as f32;
        let d = game.sim.drive.as_mut().unwrap();
        d.state.position = p0 + dir * (25.0 / 60.0) * k + Vec3::Z * 0.3;
        d.state.velocity = dir * 25.0;
        frames
            .tick_with(&mut game, &mut |game, f| {
                game.draw_between(f.alpha)?;
                let tick = game.pacing.clocks.tick;
                if tick > seen {
                    seen = tick;
                    let world = game.render.world.as_ref().map_or(0, ob_render::render::enh::tick_views::digest);
                    let water = game.sim.view.as_ref().unwrap().effects.water.tick_digest();
                    out.insert(tick - start, (world, water, probe_digest()));
                }
                Ok(())
            })
            .unwrap();
    }
    ob_render::render::probes::set_read_back_busy(0);
    let d = game.sim.drive.as_ref().unwrap();
    eprintln!("tick effects: {hz} Hz ({}): player at {:?} speed {:.1}, {} states", mode_name(&game.mode), d.state.position, d.state.velocity.length(), out.values().collect::<std::collections::BTreeSet<_>>().len());
    out
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn tick_stepped_effects_are_the_same_at_every_rate() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let ticks = 420;
    let reference = run(60.0, ticks);
    assert!(reference.len() as u64 >= ticks, "60 Hz draws every tick");
    let changes = reference.values().collect::<std::collections::BTreeSet<_>>().len();
    assert!(changes > 10, "the effects moved ({changes} distinct states)");
    for hz in [30.0, 120.0, 200.0, 0.0] {
        let other = run(hz, ticks);
        let mut common = 0;
        for (tick, v) in &other {
            if let Some(r) = reference.get(tick) {
                assert_eq!(v, r, "{hz} Hz: the effects' state differs from 60 Hz at tick {tick}");
                common += 1;
            }
        }
        assert!(common as u64 >= ticks / 3, "{hz} Hz: {common} ticks in common");
        eprintln!("tick effects: {hz} Hz identical to 60 Hz at {common} ticks");
    }
}

/// The light probes' published field: its baked cubes, bit for bit.
fn probe_digest() -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for cube in ob_render::render::probes::published_baked().unwrap_or_default() {
        cube.map(|c| c.map(|v| v.to_array().map(f32::to_bits))).hash(&mut h);
    }
    h.finish()
}

/// The light probes' one-a-tick bakes land on the tick after their draw
/// whatever the GPU's pace: with every read-back still on the GPU at its
/// first checks (a GPU busy with other work), the field at each tick is the
/// idle GPU's at the same display rate (before, a busy GPU stored each probe
/// a frame or more later and moved every probe after it: the cars' light
/// differed run to run).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_probe_field_does_not_depend_on_the_gpus_pace() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let ticks = 240;
    // Pending for more frames than a tick spans at either rate.
    for (hz, busy) in [(60.0, 3), (200.0, 8)] {
        let idle = run_with(hz, ticks, 0, true);
        let fields = idle.values().map(|v| v.2).collect::<std::collections::BTreeSet<_>>().len();
        assert!(fields > 5, "{hz} Hz: the car's drive baked probes one a tick ({fields} distinct fields)");
        let other = run_with(hz, ticks, busy, true);
        assert_eq!(other.len(), idle.len(), "{hz} Hz: the same ticks drawn");
        for (tick, v) in &other {
            assert_eq!(
                v.2, idle[tick].2,
                "{hz} Hz, read-backs pending at their first {busy} checks: the probe field differs at tick {tick}"
            );
        }
    }
}

/// The light probes' field at a tick is a function of the world ticks
/// alone: each tick bakes round the tick's car (not the drawn frame's
/// interpolated one) and one probe a tick whatever the display rate (two
/// in a 30 Hz frame, none in most 200 Hz frames), so the field after each
/// tick is the 60 Hz one bit for bit at 30, 120 and 200 Hz (before, 200 Hz
/// planned round the interpolated car and differed from tick 2; 30 Hz baked
/// one a frame, half as many a tick).
/// A game made after a shorter one in the same process steps its
/// tick-stepped effects from its own first tick: the published-tick mark
/// (`tick_views::published_through`) the shorter game left behind (below
/// this game's ticks) once made its first ticks count as published, so the
/// light probes skipped them and the field differed from a game made after
/// a longer one (the flaky `the_probe_field_is_the_same_at_every_rate`,
/// whose first run followed whatever test ran before it).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_game_after_a_shorter_one_steps_its_effects_from_its_first_tick() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    // After a longer game (its mark above this game's ticks).
    run_with(60.0, 40, 0, true);
    let after_longer = run_with(60.0, 40, 0, true);
    // After a game that ended a tick in.
    run_with(60.0, 1, 0, true);
    let after_shorter = run_with(60.0, 40, 0, true);
    assert_eq!(after_shorter, after_longer, "the effects (world, water, probe field) per tick");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_probe_field_is_the_same_at_every_rate() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let ticks = 300;
    // With Light Trails (a 60 Hz frame drawn between the ticks of a 30 Hz
    // frame) and without (the 30 Hz frame steps both ticks).
    for trails in [true, false] {
        let reference = run_with(60.0, ticks, 0, trails);
        assert!(reference.len() as u64 >= ticks, "60 Hz draws every tick");
        let fields = reference.values().map(|v| v.2).collect::<std::collections::BTreeSet<_>>().len();
        assert!(fields > 20, "the drive baked probes one a tick ({fields} distinct fields)");
        for hz in [30.0, 120.0, 200.0] {
            let other = run_with(hz, ticks, 0, trails);
            let mut common = 0;
            for (tick, v) in &other {
                if let Some(r) = reference.get(tick) {
                    assert_eq!(
                        v.2, r.2,
                        "{hz} Hz (trails {trails}): the probe field differs from 60 Hz at tick {tick}"
                    );
                    common += 1;
                }
            }
            assert!(common as u64 >= ticks / 3, "{hz} Hz: {common} ticks in common");
            let last = *reference.keys().max().unwrap();
            assert_eq!(
                other.get(&last).map(|v| v.2),
                Some(reference[&last].2),
                "{hz} Hz: the field after {last} ticks"
            );
            eprintln!(
                "probe field: {hz} Hz (trails {trails}) identical to 60 Hz at {common} ticks ({fields} fields at 60 Hz)"
            );
        }
    }
}
