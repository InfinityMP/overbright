//! The road reflection's (view 4) headlight pools and flares (moved from render/mod.rs).

use crate::render::*;

impl WorldRenderer {
    /// Upload this frame's headlight pools. 0x60D5E0 draws a pool only
    /// while the car is upright (its matrix's z-axis z, +0x28, at least
    /// 0.707); the colour goes out with alpha 0x80 (`+0x380 | 0x80000000`)
    /// as the vertex colour of world.efx, so the pool adds
    /// `2·tex·colour · tex.a·0.5`.
    pub(in crate::render) fn upload_pools(&mut self, gpu: &Gpu, pools: &[HeadlightPool]) {
        let mut vertices = Vec::new();
        let mut instances = Vec::new();
        for pool in pools.iter().filter(|p| p.transform.z_axis.z >= 0.707).take(MAX_POOLS) {
            let [r, g, b] = pool.color;
            for (position, uv) in POOL_CORNERS {
                vertices.push(Vertex { position, color: [b, g, r, 0x80], uv });
            }
            instances.push(instance_matrix(pool.transform, false, 0.0, false));
        }
        self.pool_count = instances.len() as u32;
        if self.pool_count > 0 {
            gpu.queue.write_buffer(&self.pool_vertices, 0, bytemuck::cast_slice(&vertices));
            gpu.queue.write_buffer(&self.pool_instances, 0, bytemuck::cast_slice(&instances));
        }
    }

    /// Upload this frame's road reflection flares (vertex colour as the
    /// glow sprites', [`WorldRenderer::upload_glows`]).
    pub(in crate::render) fn upload_reflection_glows(&mut self, gpu: &Gpu, quads: &[ob_assets::particles::Quad]) {
        let mut vertices = Vec::new();
        for q in quads.iter().take(MAX_REFLECTION_GLOWS) {
            let [r, g, b, a] = q.rgba;
            for i in 0..4 {
                vertices.push(Vertex { position: q.corners[i].to_array(), color: [b, g, r, a], uv: q.uv[i] });
            }
        }
        self.reflection_glow_count = (vertices.len() / 4) as u32;
        if !vertices.is_empty() {
            gpu.queue.write_buffer(&self.reflection_glow_vertices, 0, bytemuck::cast_slice(&vertices));
        }
    }
}

/// Where [`RoadProfile`] samples the road ahead, metres along the view from the player.
pub const ROAD_PROFILE_AT: [f32; 12] = [0.0, 4.0, 8.0, 13.0, 19.0, 26.0, 34.0, 43.0, 53.0, 64.0, 76.0, 90.0];
/// The steepest rise or fall between two samples a profile follows (as a grade); past it, it ends.
const ROAD_PROFILE_GRADE: f32 = 0.3;
/// A drop ahead smaller than this keeps the capture's clip at the road under the player
/// (`planar_clip_height` in world_reflect_enh.wgsl has the same value).
pub const ROAD_CLIP_DROP: f32 = 0.25;
/// How far below the road ahead the capture's clip goes once that road has dropped (the same).
pub const ROAD_CLIP_BELOW: f32 = 0.5;

/// Enhanced Reflections' plane (clone deviation, docs/notes/graphics/reflections.md "Hills"): the
/// capture's mirror height and the road's heights along the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadPlane {
    /// The capture's mirror height: the road under the player, so the road around the car keeps the
    /// capture's own pixel.
    pub height: f32,
    /// The road's heights ahead: the receivers' smooth slope (`road_profile` in
    /// world_reflect_enh.wgsl) and the capture's clip, which follows the road down a hill or over a
    /// crest (`planar_clip_height`; at the plane alone, the scenery standing on a lower road ahead
    /// would be cut away and its receivers would see through it). None: each receiver's own
    /// triangle, the clip at the plane.
    pub profile: Option<RoadProfile>,
}

/// The road's heights along the view's horizontal direction from the player, at [`ROAD_PROFILE_AT`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RoadProfile {
    pub origin: glam::Vec2,
    /// The direction's angle from +x (radians).
    pub angle: f32,
    pub heights: [f32; 12],
    /// How many of `heights` the road reached (at least 2).
    pub count: usize,
}

impl RoadPlane {
    /// A level plane at `height` with no profile (the receivers' own triangles).
    pub fn level(height: f32) -> RoadPlane {
        RoadPlane { height, profile: None }
    }

    /// The plane for a player at `origin` over the road at `ground`, the view looking along `forward`.
    /// `below(p)` is the road's height below `p` (`World::road_height_below`). Each sample is asked
    /// from just above the highest the road can have risen to since the last one, so a bridge or a
    /// roof over the road is not taken; a sample with no road, or one that rose or fell more than
    /// [`ROAD_PROFILE_GRADE`] allows (another road below, the edge of a drop), ends the profile.
    pub fn along(origin: Vec3, ground: f32, forward: Vec3, below: impl Fn(Vec3) -> Option<f32>) -> RoadPlane {
        let flat = glam::Vec2::new(forward.x, forward.y);
        if !ground.is_finite() || flat.length() < 0.2 {
            return RoadPlane::level(ground);
        }
        let dir = flat.normalize();
        let mut heights = [ground; 12];
        let mut count = 1;
        for i in 1..ROAD_PROFILE_AT.len() {
            let step = ROAD_PROFILE_AT[i] - ROAD_PROFILE_AT[i - 1];
            let prev = heights[i - 1];
            let at = origin.truncate() + dir * ROAD_PROFILE_AT[i];
            let top = prev + ROAD_PROFILE_GRADE * step + 0.5;
            match below(at.extend(top)) {
                Some(h) if h.is_finite() && h >= prev - ROAD_PROFILE_GRADE * step => {
                    heights[i] = h;
                    count = i + 1;
                }
                _ => break,
            }
        }
        for i in count..heights.len() {
            heights[i] = heights[count - 1];
        }
        let profile = (count >= 2).then_some(RoadProfile { origin: origin.truncate(), angle: dir.y.atan2(dir.x), heights, count });
        RoadPlane { height: ground, profile }
    }

    /// The capture's clip height at `p` (`planar_clip_height` in world_reflect_enh.wgsl, for tests):
    /// the plane, or down a hill a little below the profiled road at `p`'s distance along the view.
    pub fn clip_height(&self, p: glam::Vec2) -> f32 {
        let Some(profile) = self.profile else { return self.height };
        let drop = self.height - profile.height_at(p);
        self.height - (drop + ROAD_CLIP_BELOW).min(3.0 * (drop - ROAD_CLIP_DROP).max(0.0)).max(0.0)
    }
}

impl RoadProfile {
    /// The profiled road's height at `p`'s distance along the view (linear between samples; the
    /// player's road before the player, the last sample past the profile).
    pub fn height_at(&self, p: glam::Vec2) -> f32 {
        let dir = glam::Vec2::new(self.angle.cos(), self.angle.sin());
        let s = (p - self.origin).dot(dir).max(0.0);
        let last = self.count - 1;
        let i = (0..last).rev().find(|&k| s >= ROAD_PROFILE_AT[k]).unwrap_or(0);
        let t = ((s - ROAD_PROFILE_AT[i]) / (ROAD_PROFILE_AT[i + 1] - ROAD_PROFILE_AT[i])).min(1.0);
        self.heights[i] + (self.heights[i + 1] - self.heights[i]) * t
    }

    /// The main view's `Frame.road`: origin, angle, count; then the twelve heights.
    pub(in crate::render) fn uniform(&self) -> [[f32; 4]; 4] {
        let h = &self.heights;
        [
            [self.origin.x, self.origin.y, self.angle, self.count as f32],
            [h[0], h[1], h[2], h[3]],
            [h[4], h[5], h[6], h[7]],
            [h[8], h[9], h[10], h[11]],
        ]
    }
}

// Refactor: from render/mod.rs
/// Reflect the complete world about a horizontal receiving road plane.
pub(in crate::render) fn road_plane_matrix(height: f32) -> Mat4 {
    Mat4::from_cols(Vec3::X.extend(0.0), Vec3::Y.extend(0.0), (-Vec3::Z).extend(0.0), Vec3::new(0.0, 0.0, 2.0 * height).extend(1.0))
}

/// Size of view 4's target (0x5C21F0 sets 0x140 × 0xF0; 0x5BA220 creates
/// render-target record 1 with it).
pub(in crate::render) const REFLECTION_SIZE: (u32, u32) = (320, 240);

/// The off-screen reflection image (view 4).
pub(in crate::render) struct ReflectionTarget {
    pub(in crate::render) size: (u32, u32),
    pub(in crate::render) texture: wgpu::Texture,
    pub(in crate::render) color: wgpu::TextureView,
    pub(in crate::render) depth: wgpu::TextureView,
    /// Group 2 for the main pass: samples `color`.
    pub(in crate::render) bind_group: wgpu::BindGroup,
}

impl WorldRenderer {
    /// The reflection image (view 4) as last rendered, for inspection.
    pub fn reflection_image(&self) -> Option<(&wgpu::Texture, (u32, u32))> {
        self.reflection.as_ref().map(|r| (&r.texture, r.size))
    }

    pub(in crate::render) fn ensure_reflection_target(&mut self, gpu: &Gpu, size: (u32, u32)) {
        if self.reflection.as_ref().is_some_and(|r| r.size == size) {
            return;
        }
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("reflection"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: REFLECTION_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let color = texture.create_view(&Default::default());
        let depth = create_depth(gpu, size.0, size.1);
        let bind_group = bind_reflection(&gpu.device, &self.reflection_layout, &color, &depth, &self.reflection_sampler);
        self.reflection = Some(ReflectionTarget { size, texture, color, depth, bind_group });
    }
}
