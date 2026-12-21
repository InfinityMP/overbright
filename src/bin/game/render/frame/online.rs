//! The other players' cars (remote players, `online_presence`) in the window's car pass: each with its own renderer,
//! queued after the ghost. It reads the online state and writes only its own renderers, so the race's cars, the
//! traffic and the state they hash are as without it.

use super::cars::SceneGame;
use crate::*;

/// Queue the remote cars into `batch`; whether any was queued. Renderers of players gone (or whose car changed)
/// are dropped first.
#[allow(clippy::too_many_arguments)]
pub(crate) fn queue(
    g: &SceneGame<'_>,
    slots: &mut std::collections::BTreeMap<u32, (String, CarRenderer)>,
    gpu: &ob_render::render::Gpu,
    format: wgpu::TextureFormat,
    batch: &mut ob_render::render::car::CarBatch,
    cam: &ob_render::render::camera::Camera,
    aspect: f32,
    lights: &ob_render::render::car::lighting_world::WorldLights,
    settings: &options::Settings,
    env: Option<&wgpu::TextureView>,
    opts: &ob_render::render::RenderOptions,
) -> bool {
    let Some(online) = g.online.filter(|_| matches!(g.mode, Mode::Explore | Mode::Race(_))) else {
        slots.clear();
        return false;
    };
    slots.retain(|id, (model, _)| online.cars.get(id).and_then(|p| p.drawn_with.as_deref()) == Some(model.as_str()));
    let vp = cam.view_projection_depth(aspect, opts.reversed_z);
    let mut any = false;
    for (id, car, remote) in online.drawn() {
        let state = &remote.state;
        let model = remote.drawn_with.clone().unwrap_or_default();
        let (_, cr) = slots.entry(id).or_insert_with(|| (model, CarRenderer::new(gpu, car, format, opts)));
        if let Some(env) = env {
            cr.set_world_environment(gpu, env);
        }
        cr.set_lod(car_lod(cam, settings, state.position, LodDraw::InGame, opts));
        cr.queue(
            gpu,
            batch,
            vp,
            cam.view(),
            &lights.car(state.transform()),
            state.transform(),
            &state.wheel_poses(car),
            opts,
        );
        any = true;
    }
    any
}

/// Whether the remote cars are in the frame's world at all (as [`queue`]'s test).
fn live<'a>(g: &SceneGame<'a>) -> Option<&'a crate::online_presence::RemoteCars> {
    g.online.filter(|_| matches!(g.mode, Mode::Explore | Mode::Race(_)))
}

/// The headlight pools of the remote cars: the cars whose sender has them on (the game's own cars all do, `headlight_pools`).
pub(crate) fn pools(g: &SceneGame<'_>) -> Vec<HeadlightPool> {
    live(g)
        .map(|o| {
            o.drawn()
                .filter(|(_, _, r)| r.headlights)
                .map(|(_, car, r)| HeadlightPool { transform: r.state.transform(), color: car.headlight_pool_color })
                .collect()
        })
        .unwrap_or_default()
}

/// The glow sprites of the remote cars' head and brake lights, as the game's other cars have them
/// (`render::native::glows::glow_quads`: the brake lamps follow the pedal, `CarState::brake_lights`).
pub(crate) fn glows(g: &SceneGame<'_>, camera: &Camera, aspect: f32) -> Vec<ob_assets::particles::Quad> {
    let mut quads = Vec::new();
    let Some(online) = live(g) else { return quads };
    let axes = CameraAxes::look(camera.forward(), camera.up);
    let view = ob_assets::glow::View {
        eye: camera.position,
        right: axes.right,
        down: axes.down,
        forward: axes.forward,
        view_projection: camera.view_projection(aspect),
        scale: ob_render::render::cull_scale(camera.game_fov.unwrap_or(camera.fov_y)),
        front_end: false,
    };
    for (_, car, r) in online.drawn().filter(|(_, _, r)| r.state.position.distance(camera.position) < GLOW_RANGE_M) {
        let state = &r.state;
        ob_assets::glow::car_sprites_faded(&view, &car.light_flares, state.transform(), car.headlight_pool_color, state.brake_lights(false), 1.0, &mut quads);
    }
    quads
}

/// Remote cars farther than this throw no glow sprites (metres).
const GLOW_RANGE_M: f32 = 250.0;

/// The remote cars in a still (`--shot`, one frame drawn car by car as the shots draw the other cars): the dev
/// harness's way to look at them; the window uses [`queue`].
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_still(
    g: &SceneGame<'_>,
    slots: &mut std::collections::BTreeMap<u32, (String, CarRenderer)>,
    gpu: &ob_render::render::Gpu,
    format: wgpu::TextureFormat,
    samples: u32,
    encoder: &mut wgpu::CommandEncoder,
    color: &wgpu::TextureView,
    depth: &wgpu::TextureView,
    cam: &ob_render::render::camera::Camera,
    aspect: f32,
    world: &ob_assets::world::World,
    settings: &options::Settings,
    env: &wgpu::TextureView,
    opts: &ob_render::render::RenderOptions,
) {
    let Some(online) = live(g) else { return };
    let vp = cam.view_projection_depth(aspect, opts.reversed_z);
    for (id, car, remote) in online.drawn() {
        let state = &remote.state;
        let model = remote.drawn_with.clone().unwrap_or_default();
        let (_, cr) = slots.entry(id).or_insert_with(|| (model, CarRenderer::new(gpu, car, format, opts)));
        cr.set_world_environment(gpu, env);
        cr.set_lod(car_lod(cam, settings, state.position, LodDraw::InGame, opts));
        cr.render_sampled(
            gpu,
            samples,
            encoder,
            color,
            depth,
            vp,
            cam.view(),
            &CarLighting::in_world(world, cam, state.transform(), opts),
            state.transform(),
            &state.wheel_poses(car),
            opts,
        );
    }
}
