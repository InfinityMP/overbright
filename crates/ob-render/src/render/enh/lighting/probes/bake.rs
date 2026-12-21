use super::*;
// ---------------------------------------------------------------------
// GPU side: the bake target and the read-back.

use crate::render::{FrameParams, FrameUniform, Gpu, PassCull, WorldRenderer, WorldView};

/// Bytes per read-back row (wgpu's 256-byte alignment).
pub(in crate::render) const ROW_BYTES: u32 = 256;

/// The outcome of a GPU read-back map, set by its `map_async` callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::render) enum MapState {
    Pending,
    Ready,
    Failed,
}

/// A read-back map's tri-state flag: a failed map (device lost, out of
/// memory) must be seen as failed, not as "still pending".
#[derive(Default)]
pub(in crate::render) struct MapFlag(std::sync::atomic::AtomicU8, std::sync::atomic::AtomicU32);

impl MapFlag {
    pub(in crate::render) fn set(&self, ok: bool) {
        self.0.store(if ok { 1 } else { 2 }, std::sync::atomic::Ordering::Release);
    }

    pub(in crate::render) fn state(&self) -> MapState {
        // `read_back_busy` (a test aid): the first checks see it pending.
        if self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < read_back_busy() {
            return MapState::Pending;
        }
        match self.0.load(std::sync::atomic::Ordering::Acquire) {
            0 => MapState::Pending,
            1 => MapState::Ready,
            _ => MapState::Failed,
        }
    }

    /// Drives `poll` (false = the device poll itself failed) until the map
    /// settles, at most `polls` times; a map still pending after that, or a
    /// failing poll, counts as failed.
    pub(in crate::render) fn wait(&self, polls: u32, mut poll: impl FnMut() -> bool) -> MapState {
        for _ in 0..polls {
            match self.state() {
                MapState::Pending => {
                    if !poll() {
                        break;
                    }
                }
                s => return s,
            }
        }
        match self.state() {
            MapState::Pending => MapState::Failed,
            s => s,
        }
    }
}

/// Says once that a probe read-back failed.
pub(in crate::render) fn warn_read_back_failed() {
    static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
        log::warn!("light probes: a read-back failed; the probe is skipped");
    }
}

pub(in crate::render) struct ProbeBaker {
    field: Arc<RwLock<ProbeField>>,
    faces: Vec<wgpu::TextureView>,
    texture: wgpu::Texture,
    depth: wgpu::TextureView,
    frames: Vec<(wgpu::Buffer, wgpu::BindGroup)>,
    readback: wgpu::Buffer,
    /// The probe being read back and whether its map has completed.
    pending: Option<(u32, Arc<MapFlag>)>,
    /// The pending probe was given up by a set-up's switch after it was
    /// drawn: its read-back is not stored.
    discard: bool,
    /// The race direction the field was baked under (the environment view
    /// culls the forward-only and backward-only scenery by it).
    reversed: Option<bool>,
    /// Probes given up since the last drive's start (the tests).
    released: usize,
    /// The last world tick a bake was planned at
    /// (`render::enh::tick_views`): at most one new probe a tick.
    gate: crate::render::enh::tick_views::TickGate,
    /// A frame without a tick baked an arrival burst: the field's cubes and
    /// rebake flag before it, put back when the next tick steps
    /// ([`ProbeBaker::drop_preview`]).
    preview: Option<(Vec<Option<[Vec3; 6]>>, bool)>,
}

/// The six face axes in world XYZ (`env_face_axes` of the enhanced cube).
pub(in crate::render) fn face_axes() -> [(Vec3, Vec3, Vec3); 6] {
    crate::render::env_face_axes(Vec3::X, Vec3::Y, Vec3::Z)
}

/// Which ambient-cube slot (+x, −x, +y, −y, +z, −z) a face looks along.
pub(in crate::render) fn slot_of(forward: Vec3) -> usize {
    let a = forward.abs();
    if a.x >= a.y && a.x >= a.z {
        usize::from(forward.x < 0.0)
    } else if a.y >= a.z {
        2 + usize::from(forward.y < 0.0)
    } else {
        4 + usize::from(forward.z < 0.0)
    }
}

/// Where and with what a bake step draws: a world tick's player car,
/// drawn sections and game clock (a draw without published ticks: the
/// draw's own).
pub(in crate::render) struct BakeAt {
    /// The point the probes are planned round (the player's car; without
    /// one, the eye).
    pub(in crate::render) at: Vec3,
    /// The sections a probe draws (`visible_sections`).
    pub(in crate::render) visible: Vec<bool>,
    /// The game clock the probe's scenery animates by.
    pub(in crate::render) time: f32,
}

impl WorldRenderer {
    /// Light Probes: bake the probes near the player's car (one a world
    /// tick, or a burst on arrival) and publish the field for the car
    /// lighting.
    ///
    /// Each world tick the frame carries is one step, with that tick's car,
    /// sections and clock (not the drawn, interpolated frame's): at 30 Hz a
    /// frame steps two ticks, at 200 Hz most frames step none, so the field
    /// at tick n is the same at every display rate. A draw without
    /// published ticks (shots, the front end) steps once with its own.
    pub(in crate::render) fn bake_probes(&mut self, gpu: &Gpu, params: &FrameParams) {
        if !params.opts.light_probes {
            return;
        }
        let _span = ob_core::prof::acc::span("world: light probes");
        if !self.ensure_probe_baker(gpu) {
            return;
        }
        let _ = gpu.device.poll(wgpu::PollType::Poll);
        let mut baker = self.probes.take().unwrap();
        let frame = crate::render::enh::tick_views::frame();
        let at_tick = |v: &crate::render::enh::tick_views::TickView| BakeAt {
            at: v.car.unwrap_or(v.camera.position),
            visible: crate::render::native::world::plan::visible_of(v.sections.as_deref()),
            time: v.time,
        };
        let mut steps: Vec<BakeAt> = match baker.gate.due(frame.as_deref()) {
            // Around the player's car (the first headlight pool; the
            // probes light the car, `terms_at`), not the eye: a camera
            // flying away from the car (replays, photo mode, the bench's
            // fountain orbit) baked new probes every frame. Without a
            // car: the eye.
            crate::render::enh::tick_views::Due::Draw => vec![BakeAt {
                at: params.headlight_pools.first().map_or(params.camera.position, |p| p.transform.w_axis.truncate()),
                visible: crate::render::visible_sections(params),
                time: params.time,
            }],
            crate::render::enh::tick_views::Due::Ticks(views) => views.iter().map(at_tick).collect(),
        };
        // A tick steps from the field the ticks left: a frame without a
        // tick's arrival burst is given up first.
        if !steps.is_empty() {
            baker.drop_preview();
        }
        for step in &steps {
            self.bake_step(gpu, &mut baker, params, step);
        }
        // A frame without a tick: only an arrival burst, round the car as
        // the drive holds it now, and kept only until the next tick steps
        // (which plans its own round the tick's car). Between two ticks the
        // car and the field are as the newest tick's step left them, so
        // this finds none; it runs after a change outside the ticks (a
        // load, a reset), so a drive's first frame has its nearest probes
        // whether or not a tick came before it, and the field at each tick
        // is the same whether or not such a frame was drawn.
        if steps.is_empty()
            && let Some(live) = frame.as_deref().and_then(|f| f.live.as_ref())
        {
            let step = at_tick(live);
            self.preview_burst(gpu, &mut baker, params, &step);
            steps.push(step);
        }
        publish(Some(baker.field.clone()));
        if log_on() {
            let field = baker.field.read().unwrap();
            let eye = steps.last().map_or(params.camera.position, |s| s.at);
            let near = field.near(eye, 40.0);
            log::warn!(
                "light probes: {} placed, {} baked, eye {eye}, near {:?}",
                field.positions.len(),
                field.baked.iter().filter(|b| b.is_some()).count(),
                near.iter().take(3).map(|(d, i)| (*d, field.baked[*i as usize])).collect::<Vec<_>>()
            );
        }
        self.probes = Some(baker);
    }

    /// A frame without a tick: an arrival burst round `step.at` if one is
    /// due and no probe is in flight, the field before it set aside
    /// ([`ProbeBaker::drop_preview`] puts it back at the next tick).
    fn preview_burst(&self, gpu: &Gpu, baker: &mut ProbeBaker, params: &FrameParams, step: &BakeAt) {
        if baker.pending.is_some() {
            return;
        }
        let plan = baker.field.read().unwrap().plan(step.at);
        if let BakePlan::Burst(near) = plan {
            if baker.preview.is_none() {
                let field = baker.field.read().unwrap();
                baker.preview = Some((field.baked.clone(), field.rebake));
            }
            self.burst(gpu, baker, params, step, near);
        }
    }

    /// One bake step (a world tick): the last probe's read-back stored,
    /// then the next probe (or an arrival burst) planned round `step.at` and
    /// drawn.
    fn bake_step(&self, gpu: &Gpu, baker: &mut ProbeBaker, params: &FrameParams, step: &BakeAt) {
        let device = &gpu.device;
        // The last probe's read-back is stored on the next tick, waited for
        // there if the GPU has not finished it: when it lands then depends
        // on the ticks alone, not on how busy the GPU is (a busy GPU stored
        // it a tick or more later, and every probe after it moved too: the
        // cars' light at a tick differed run to run and across rates).
        // Frames between two ticks step nothing and leave it pending; a
        // frame that steps two ticks (30 Hz) waits for the first tick's
        // probe at the second, as a 60 Hz frame does a tick later.
        if let Some((probe, done)) = baker.pending.clone() {
            // Held as still on the GPU (`read_back_lag`, a test aid: the
            // arrival burst below then meets a read-back in flight).
            let state = if read_back_lag() {
                MapState::Pending
            } else {
                done.wait(64, || device.poll(wgpu::PollType::wait_indefinitely()).is_ok())
            };
            match state {
                MapState::Ready if baker.discard => {
                    baker.readback.unmap();
                    baker.pending = None;
                    baker.discard = false;
                }
                MapState::Ready => baker.finish(probe),
                MapState::Failed => {
                    warn_read_back_failed();
                    baker.pending = None;
                    baker.discard = false;
                }
                MapState::Pending => {}
            }
        }
        // A race direction other than the one the field was baked under:
        // the probes that see scenery whose culling it switches are baked
        // again.
        if baker.reversed.is_some_and(|r| r != params.reversed) {
            let bounds = self.direction_switched_bounds();
            self.release_probes(baker, &bounds);
        }
        baker.reversed = Some(params.reversed);
        let mut plan = baker.field.read().unwrap().plan(step.at);
        // Arrival while the last single probe's read-back is still on the
        // GPU (a slow or busy GPU): that read-back is waited for here, so
        // the burst runs in this step as on a GPU that had finished it,
        // instead of a tick or more later (the first frame of a drive or a
        // race would light the cars without their nearest probes).
        if matches!(plan, BakePlan::Burst(_))
            && let Some((probe, done)) = baker.pending.clone()
        {
            match done.wait(64, || device.poll(wgpu::PollType::wait_indefinitely()).is_ok()) {
                MapState::Ready if baker.discard => {
                    baker.readback.unmap();
                    baker.pending = None;
                    baker.discard = false;
                }
                MapState::Ready => baker.finish(probe),
                _ => {
                    warn_read_back_failed();
                    baker.pending = None;
                    baker.discard = false;
                }
            }
            plan = baker.field.read().unwrap().plan(step.at);
        }
        match plan {
            // Arrival: every unbaked probe within the burst radius now. Each
            // probe is drawn and copied into a read-back buffer of its own
            // and submitted without waiting for the one before, then the
            // maps are waited for together: one wait for the GPU for the
            // whole burst instead of one per probe (each wait costs a turn
            // of the GPU's queue when another program is drawing too). The
            // probes are drawn with the same commands in the same order and
            // stored in the same order, so the field is the same.
            BakePlan::Burst(near) if baker.pending.is_none() => self.burst(gpu, baker, params, step, near),
            // One probe a world tick (a draw without published ticks: one
            // a draw).
            BakePlan::One(i) if baker.pending.is_none() => {
                baker.field.write().unwrap().rebake = false;
                self.bake_one(gpu, baker, params, step, i)
            }
            BakePlan::Nothing => baker.field.write().unwrap().rebake = false,
            _ => {}
        }
    }

    /// An arrival burst: every probe of `near` drawn, read back and stored
    /// now.
    fn burst(&self, gpu: &Gpu, baker: &mut ProbeBaker, params: &FrameParams, step: &BakeAt, near: Vec<u32>) {
        let device = &gpu.device;
        let serial = burst_serial();
        let burst: Vec<(u32, wgpu::Buffer, Arc<MapFlag>)> = near
            .into_iter()
            .map(|i| {
                let readback = ProbeBaker::readback_buffer(device);
                let done = self.draw_probe(gpu, baker, params, step, i, &readback);
                if serial {
                    // The check aid: each probe waited for before the next.
                    done.wait(64, || device.poll(wgpu::PollType::wait_indefinitely()).is_ok());
                }
                (i, readback, done)
            })
            .collect();
        for (i, readback, done) in &burst {
            if done.wait(64, || device.poll(wgpu::PollType::wait_indefinitely()).is_ok()) != MapState::Ready {
                // Give up for this step.
                warn_read_back_failed();
                break;
            }
            baker.store(*i, readback);
        }
        baker.field.write().unwrap().rebake = false;
    }

    /// The probe field along the region's roads and its baker, made once
    /// (false: no region to place them in). Also at a drive's load
    /// ([`WorldRenderer::warm_drive`]).
    pub(in crate::render) fn ensure_probe_baker(&mut self, gpu: &Gpu) -> bool {
        if self.probes.is_none() {
            let Some((root, region)) = self.probe_source.clone() else { return false };
            let field = Arc::new(RwLock::new(ProbeField::along_roads(&region_routes(&root, &region))));
            self.probes = Some(ProbeBaker::new(gpu, self, field));
        }
        true
    }

    /// Light Probes at a drive's start, once its barriers are set up (every
    /// path: a new renderer, a kept one's reset, the menus' kept world, a
    /// drive kept on the spot): the probes whose bake can see a placement
    /// the set-up shows, hides or moves since the last drive are given up and
    /// baked again — the nearest at once in the first frame, as a fresh
    /// load bakes them — the others kept. Nothing to do when no placement
    /// changed (a probe draws only placements; the fog maps are the world's
    /// and the same for every drive).
    ///
    /// `on`: Light Probes in force. Off, nothing is recorded and a field
    /// left from before is dropped (made anew if the row is turned on).
    pub fn new_drive_probes(&mut self, world: &ob_assets::world::World, on: bool) {
        if !on {
            if self.probes.take().is_some() {
                publish(None);
            }
            self.probe_scene = None;
            return;
        }
        let now: Vec<(bool, glam::Mat4)> =
            world.placements.iter().map(|p| (p.flags & ob_assets::world::HIDDEN_FLAG != 0, p.transform)).collect();
        let was = self.probe_scene.replace(now);
        let Some(mut baker) = self.probes.take() else { return };
        baker.drop_preview();
        baker.released = 0;
        match &was {
            Some(was) => {
                let bounds = self.scene_switched_bounds(world, was);
                self.release_probes(&mut baker, &bounds);
            }
            // Baked before any record (none: a field is made in a drive's
            // frames, after its start): all of it again.
            None => {
                let f = baker.field.clone();
                let mut field = f.write().unwrap();
                baker.released = field.baked.iter().filter(|b| b.is_some()).count();
                field.baked.fill(None);
                field.rebake = true;
                baker.discard = baker.pending.is_some();
            }
        }
        self.probes = Some(baker);
    }

    /// The bounds (before and after) of the placements shown in either
    /// state whose hidden flag or transform differs between `was` and the
    /// record now, for the groups the environment view can draw.
    fn scene_switched_bounds(&self, world: &ob_assets::world::World, was: &[(bool, glam::Mat4)]) -> Vec<(Vec3, f32)> {
        let Some(now) = self.probe_scene.as_ref() else { return Vec::new() };
        let mut bounds = Vec::new();
        for (i, (a, b)) in was.iter().zip(now).enumerate() {
            if a == b || (a.0 && b.0) {
                continue;
            }
            let has_matrix = world.placements[i].flags & crate::render::NO_MATRIX_FLAG == 0;
            for &slot in self.placement_slots.get(i).map_or(&[][..], |s| &s[..]) {
                let g = self.slot_group[slot as usize] as usize;
                if !self.environment_can_draw(g) {
                    continue;
                }
                let local = self.group_local[g];
                for (hidden, m) in [a, b] {
                    if !hidden {
                        bounds.push(crate::render::instance_spheres(local, *m, has_matrix)[0]);
                    }
                }
            }
        }
        bounds
    }

    /// The bounds of the instances of groups the environment view culls in
    /// one race direction and not in the other.
    fn direction_switched_bounds(&self) -> Vec<(Vec3, f32)> {
        let spheres = self.slot_spheres.read().unwrap();
        let mut bounds = Vec::new();
        for (g, (is_sky, flags, _, instances)) in self.group_key.iter().enumerate() {
            let env = WorldView::Environment;
            if *is_sky || env.culls(*flags, false) == env.culls(*flags, true) || !self.environment_can_draw(g) {
                continue;
            }
            bounds.extend(instances.clone().map(|i| spheres[i as usize][0]));
        }
        bounds
    }

    /// Whether the environment view (a probe's bake) draws group `g` in
    /// some race direction: not the dome, which follows the probe.
    fn environment_can_draw(&self, g: usize) -> bool {
        let (is_sky, flags, _, _) = self.group_key[g];
        let env = WorldView::Environment;
        !is_sky && !(env.culls(flags, false) && env.culls(flags, true))
    }

    /// Gives up the baked probes that see one of `bounds` (a pending
    /// probe among them is not stored).
    fn release_probes(&self, baker: &mut ProbeBaker, bounds: &[(Vec3, f32)]) {
        if bounds.is_empty() {
            return;
        }
        let pending = baker.pending.as_ref().map(|p| p.0);
        let f = baker.field.clone();
        let mut field = f.write().unwrap();
        let released = field.release_seeing(bounds, crate::render::ENV_FAR);
        // A probe drawn but not read back yet is drawn with the scenery
        // before the switch when a bound is within its reach.
        if let Some(p) = pending {
            let c = field.positions[p as usize];
            let far = crate::render::ENV_FAR;
            if bounds.iter().any(|&(b, r)| ((b - c).abs() - Vec3::splat(far)).max(Vec3::ZERO).length_squared() <= r * r)
            {
                baker.discard = true;
                field.rebake = true;
            }
        }
        baker.released += released.len();
        if log_on() {
            log::warn!("light probes: {} given up by a set-up's switch", released.len());
        }
    }

    /// The probes' field dropped as a new renderer has it (none yet: made
    /// and baked anew), the tests' reference for the field a fresh load
    /// bakes.
    pub fn probes_afresh(&mut self) {
        self.probes = None;
        publish(None);
    }

    /// Probes given up since the last drive's start (None: no field yet).
    pub fn probes_released(&self) -> Option<usize> {
        self.probes.as_ref().map(|b| b.released)
    }

    /// Draw probe `i`'s six faces and start their read-back.
    pub(super) fn bake_one(&self, gpu: &Gpu, baker: &mut ProbeBaker, params: &FrameParams, step: &BakeAt, i: u32) {
        let done = self.draw_probe(gpu, baker, params, step, i, &baker.readback);
        baker.pending = Some((i, done));
    }

    /// Draw probe `i`'s six faces, copy them into `readback` and start its
    /// map (the flag is set when the map completes). The submission is
    /// not waited for.
    fn draw_probe(
        &self,
        gpu: &Gpu,
        baker: &ProbeBaker,
        params: &FrameParams,
        step: &BakeAt,
        i: u32,
        readback: &wgpu::Buffer,
    ) -> Arc<MapFlag> {
        let centre = baker.field.read().unwrap().positions[i as usize];
        let visible = &step.visible;
        let main_lod = if params.display.world_lod_b { crate::render::MAIN_LOD_B } else { crate::render::MAIN_LOD };
        let fog = params.fog.unwrap_or(crate::render::NO_FOG);
        let projection = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_2, 1.0, 0.5, crate::render::ENV_FAR);
        let planes = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z]
            .map(|n| n.extend(crate::render::ENV_FAR - n.dot(centre)))
            .to_vec();
        let cube =
            PassCull { planes, mirrored: false, eye: centre, forward: Vec3::Z, scale: 0.0, min_size: 0.0, fades: None };
        let mut encoder =
            gpu.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("light probe") });
        // The GPU's time timed from here (the submissions before excluded).
        crate::prof::gpu::mark(&mut encoder, crate::prof::gpu::GAP);
        let core = &self.core;
        let groups = core.kept_groups(visible, &cube, WorldView::Environment, params.reversed, false, None, main_lod);
        for (f, (r, d, fwd)) in face_axes().into_iter().enumerate() {
            let rotation =
                glam::Mat4::from_cols(r.extend(0.0), (-d).extend(0.0), (-fwd).extend(0.0), Vec4::W).transpose();
            let view_proj = projection * rotation * glam::Mat4::from_translation(-centre);
            let uniform = FrameUniform {
                view_proj: view_proj.to_cols_array_2d(),
                camera: centre.extend(1.0).to_array(),
                forward: fwd.extend(0.0).to_array(),
                fog_value: [fog.value[0], fog.value[1], fog.value[2], 0.0],
                fog_color: [fog.color[0], fog.color[1], fog.color[2], 1.0],
                clip: [f32::MIN, step.time, 0.0, 0.0],
                cull: [crate::render::cull_scale(std::f32::consts::FRAC_PI_2), 0.0, 0.0, 0.0],
                headlight: [[0.0; 4]; 5],
                wet: [0.0; 4],
                lamps: [0.0; 4],
                cluster: [0.0; 4],
                cluster_near: [0.0; 4],
                road: [[0.0; 4]; 4],
            };
            gpu.queue.write_buffer(&baker.frames[f].0, 0, bytemuck::bytes_of(&uniform));
            let cull = PassCull {
                planes: crate::render::frustum_planes(view_proj),
                mirrored: false,
                eye: centre,
                forward: fwd,
                scale: crate::render::cull_scale(std::f32::consts::FRAC_PI_2),
                min_size: 0.0,
                fades: None,
            };
            let order = core.group_order(&core.kept_groups(
                visible,
                &cull,
                WorldView::Environment,
                params.reversed,
                false,
                Some(&groups),
                main_lod,
            ));
            core.draw_pass(
                &mut encoder,
                &baker.faces[f],
                &baker.depth,
                wgpu::Color::BLACK,
                &baker.frames[f].1,
                &core.no_reflection,
                &order,
                step.time,
                None,
                WorldView::Environment,
                (0, 0),
            );
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &baker.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(ROW_BYTES),
                    rows_per_image: Some(SIZE),
                },
            },
            wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 6 },
        );
        crate::prof::gpu::mark(&mut encoder, "world: light probes");
        gpu.queue.submit([encoder.finish()]);
        let done = Arc::new(MapFlag::default());
        let flag = done.clone();
        readback.slice(..).map_async(wgpu::MapMode::Read, move |r| flag.set(r.is_ok()));
        done
    }
}

impl ProbeBaker {
    pub(super) fn new(gpu: &Gpu, renderer: &WorldRenderer, field: Arc<RwLock<ProbeField>>) -> ProbeBaker {
        let device = &gpu.device;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("light probe"),
            size: wgpu::Extent3d { width: SIZE, height: SIZE, depth_or_array_layers: 6 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::render::REFLECTION_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let faces = (0..6)
            .map(|i| {
                texture.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: i,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        let placeholder = crate::render::lamps::LampBindings::placeholder(device);
        let frames = (0..6)
            .map(|_| {
                let buffer = crate::render::zeroed_buffer(
                    device,
                    &wgpu::BufferDescriptor {
                        label: Some("light probe frame"),
                        size: std::mem::size_of::<FrameUniform>() as u64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    },
                );
                let group = renderer.frame_group(device, &buffer, &placeholder);
                (buffer, group)
            })
            .collect();
        let readback = ProbeBaker::readback_buffer(device);
        ProbeBaker {
            field,
            faces,
            texture,
            depth: crate::render::transient_depth(gpu, SIZE, SIZE),
            frames,
            readback,
            pending: None,
            discard: false,
            reversed: None,
            released: 0,
            gate: Default::default(),
            preview: None,
        }
    }

    /// The field as the ticks left it: a frame without a tick's arrival
    /// burst given up (the next tick plans its own round the tick's car).
    pub(super) fn drop_preview(&mut self) {
        if let Some((baked, rebake)) = self.preview.take() {
            let mut field = self.field.write().unwrap();
            field.baked = baked;
            field.rebake = rebake;
        }
    }

    /// A buffer one probe's six faces are read back through.
    fn readback_buffer(device: &wgpu::Device) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("light probe read-back"),
            size: u64::from(ROW_BYTES * SIZE * 6),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Store the pending probe's ambient cube from the baker's own
    /// read-back buffer.
    pub(super) fn finish(&mut self, probe: u32) {
        let readback = self.readback.clone();
        self.store(probe, &readback);
        self.pending = None;
    }

    /// Store probe `probe`'s ambient cube from `readback`, whose map has
    /// completed (the buffer is unmapped again).
    fn store(&mut self, probe: u32, readback: &wgpu::Buffer) {
        let means = {
            let Ok(data) = readback.slice(..).get_mapped_range() else {
                return;
            };
            face_means(&data, ROW_BYTES as usize)
        };
        readback.unmap();
        let mut cube = [Vec3::ZERO; 6];
        for (f, (_, _, fwd)) in face_axes().into_iter().enumerate() {
            cube[slot_of(fwd)] = means[f];
        }
        if log_on() {
            let chroma: f32 = cube.iter().map(|c| (*c - Vec3::splat(c.dot(LUMA_WEIGHTS))).length()).fold(0.0, f32::max);
            log::warn!(
                "probe {probe} at {} chroma {chroma:.3} cube {cube:?}",
                self.field.read().unwrap().positions[probe as usize]
            );
        }
        self.field.write().unwrap().baked[probe as usize] = Some(cube);
    }
}
