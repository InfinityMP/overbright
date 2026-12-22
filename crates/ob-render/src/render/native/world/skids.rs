//! The tyre skid marks (`ob_sim::skidmarks`): upload and draw.
//!
//! 0x5D7E80 draws them in the main view only, after the scenery and
//! before the motion blur and the cars (0x5CB2B5), each segment a quad
//! (0x5D30E0 → 0x5C7E90) with the surface's texture (0x876C80) and its
//! own blend, world.efx bound (fogged, `2·tex·v0`), depth-tested, colour
//! 0x80 grey and the alpha the strip's.

use crate::render::*;

impl WorldRenderer {
    /// This frame's skid segments: `quads` in draw order.
    pub fn upload_skids(&mut self, gpu: &Gpu, quads: &[ob_sim::skidmarks::SkidQuad]) {
        self.skid_runs.clear();
        let mut vertices = Vec::with_capacity(quads.len().min(MAX_SKID_QUADS) * 4);
        const UV: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        for q in quads {
            let Some(texture) = ob_sim::skidmarks::surface_texture(q.surface).map(ob_formats::formats::hash::bin_hash)
            else {
                continue;
            };
            if !self.particle_textures.contains_key(&texture) {
                continue;
            }
            if vertices.len() / 4 >= MAX_SKID_QUADS {
                break;
            }
            let n = (vertices.len() / 4) as u32;
            match self.skid_runs.last_mut() {
                Some(run) if run.0 == texture => run.2 += 1,
                _ => self.skid_runs.push((texture, n, 1)),
            }
            for i in 0..4 {
                vertices.push(Vertex {
                    position: q.corners[i].to_array(),
                    color: [0x80, 0x80, 0x80, q.alpha[i]],
                    uv: UV[i],
                });
            }
        }
        if !vertices.is_empty() {
            gpu.queue.write_buffer(&self.skid_vertices, 0, bytemuck::cast_slice(&vertices));
        }
    }

    /// Draw the uploaded segments into the main view's `color` against
    /// its `depth`.
    pub fn draw_skids(&self, encoder: &mut wgpu::CommandEncoder, color: &wgpu::TextureView, depth: &wgpu::TextureView) {
        if self.skid_runs.is_empty() {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("skid marks"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: color,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: depth,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, &self.scene_group(), &[]);
        pass.set_bind_group(2, &self.no_reflection, &[]);
        pass.set_vertex_buffer(0, self.skid_vertices.slice(..));
        pass.set_vertex_buffer(1, self.particle_instance.slice(..));
        pass.set_index_buffer(self.particle_indices.slice(..), wgpu::IndexFormat::Uint32);
        let mut bound = usize::MAX;
        let scene = self.scene_pipelines();
        for &(texture, first, count) in &self.skid_runs {
            let (slot, key) = self.particle_textures[&texture];
            pass.set_pipeline(&scene.pipelines[&key]);
            self.set_texture(&mut pass, slot, &mut bound);
            pass.draw_indexed(first * 6..(first + count) * 6, 0, 0..1);
        }
        drop(pass);
        crate::prof::gpu::mark(encoder, "graphics: skid marks");
    }
}
