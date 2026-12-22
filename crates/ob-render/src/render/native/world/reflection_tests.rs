use super::*;

#[test]
fn road_capture_detail_policy_preserves_native_and_follows_main_when_enabled() {
    assert_eq!(reflection_capture_quality(false, MAIN_LOD, 17.0), (LOW_LOD, 32.0));
    assert_eq!(reflection_capture_quality(false, MAIN_LOD_B, 17.0 / 3.0), (LOW_LOD, 32.0));
    assert_eq!(reflection_capture_quality(true, MAIN_LOD, 17.0), (MAIN_LOD, 17.0));
    assert_eq!(reflection_capture_quality(true, MAIN_LOD_B, 17.0 / 3.0), (MAIN_LOD_B, 17.0 / 3.0));
}

/// Synthetic receiving plane and high-frequency capture: no game assets.
/// Also validates array/multiview source variants and reflective fade/coverage pipelines.
#[test]
#[ignore = "requires a GPU adapter; run serially with --ignored"]
fn road_reflection_gpu_native_restore_angle_and_mask() {
    let gpu = pollster::block_on(Gpu::new(None, wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()))).unwrap();
    let shared = WorldShared::new(None, gpu.build_tag());
    for arrays in [false, true] {
        if arrays && !gpu.device.features().contains(wgpu::Features::IMMEDIATES) { continue; }
        for multiview in [false, true] {
            if multiview && !gpu.device.features().contains(wgpu::Features::MULTIVIEW) { continue; }
            shared.mode(&gpu.device, arrays, multiview);
        }
        let mode = shared.mode(&gpu.device, arrays, false);
        for fade in [0, 1, 2] {
            for coverage in [false, true] {
                let key = PipelineKey { effect: Effect::Reflect, blend: Blend::None, alpha_test: true };
                make_pipeline(&gpu.device, &Default::default(), &mode.layout, &mode.shader, key, wgpu::TextureFormat::Rgba8Unorm, wgpu::ColorWrites::ALL, None,
                    SceneMode { samples: if coverage { 4 } else { 1 }, reversed: false, coverage, hdr: false, lamps: false, modern: 0, bias_q: 0, lamp_features: 0, shade: 0, planar: false }, None, fade);
            }
        }
    }
    let mode = shared.mode(&gpu.device, false, false);
    let key = PipelineKey { effect: Effect::Reflect, blend: Blend::None, alpha_test: false };
    let pipeline = make_pipeline(&gpu.device, &Default::default(), &mode.layout, &mode.shader, key, wgpu::TextureFormat::Rgba8Unorm, wgpu::ColorWrites::ALL, None, SceneMode::NATIVE, None, 0);
    let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
    let mut capture = Vec::new();
    for y in 0..64 { for x in 0..64 { let c = if (x + y) % 2 == 0 { 128 } else { 0 }; capture.extend([c, c, c, 255]); } }
    let capture_view = upload_rgba(&gpu, 64, 64, &capture);
    let reflection = bind_reflection(&gpu.device, &make_reflection_layout(&gpu.device), &capture_view, &create_depth(&gpu, 64, 64), &sampler);
    let vertices: Vec<Vertex> = [[-1.0, -1.0, 0.5], [1.0, -1.0, 0.5], [1.0, 1.0, 0.5], [-1.0, -1.0, 0.5], [1.0, 1.0, 0.5], [-1.0, 1.0, 0.5]].into_iter().map(|position| Vertex { position, color: [255; 4], uv: [0.5; 2] }).collect();
    let vertices = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&vertices), usage: wgpu::BufferUsages::VERTEX });
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[] });
    let color = target.create_view(&Default::default());
    let depth = create_depth(&gpu, 64, 64);
    let lamp_placeholder = super::lamps::LampBindings::placeholder(&gpu.device);
    let render = |enhanced: bool, eye: Vec3, mask: u8, surface: Mat4| {
        let instances = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&surface.to_cols_array()), usage: wgpu::BufferUsages::VERTEX });
        let material_view = upload_rgba(&gpu, 1, 1, &[16, 16, 16, mask]);
        let material = bind_world_texture(&gpu.device, &make_texture_layout(&gpu.device, "material", true), &sampler, &material_view, &Scroll::default());
        let uniform = FrameUniform { view_proj: surface.inverse().to_cols_array_2d(), camera: surface.transform_point3(eye).extend(1.0).to_array(), forward: [0.0, 0.0, 1.0, 0.0], fog_value: [0.0, 0.0, 1.0, 0.0], fog_color: [0.0; 4], clip: [if enhanced { 1.0 } else { f32::MIN }, 0.0, 0.0, 0.0], cull: [0.0; 4], headlight: [[0.0; 4]; 5], wet: [0.0; 4], lamps: [0.0; 4], cluster: [0.0; 4], cluster_near: [0.0; 4], road: [[0.0; 4]; 4] };
        let buffer = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::bytes_of(&uniform), usage: wgpu::BufferUsages::UNIFORM });
        let frame = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &frame_layout(&gpu.device), entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&material_view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
        ].into_iter().chain(lamp_placeholder.entries()).collect::<Vec<_>>() });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &color, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }), timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &frame, &[]);
            pass.set_bind_group(1, &material, &[]);
            pass.set_bind_group(2, &reflection, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_vertex_buffer(1, instances.slice(..));
            pass.draw(0..6, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
        read_back(&gpu, &target, 64, 64)
    };
    let eye = Vec3::new(0.0, 0.0, 3.0);
    let native = render(false, eye, 255, Mat4::IDENTITY);
    for (pixel, source) in native.chunks_exact(4).zip(capture.chunks_exact(4)) {
        assert_eq!(pixel, &[source[0] + 32, source[0] + 32, source[0] + 32, 255], "native formula remains 2*base + reflection");
    }
    let enhanced = render(true, eye, 255, Mat4::IDENTITY);
    assert!(native != enhanced, "enhanced mode must affect reflected pixels");
    assert!(native == render(false, eye, 255, Mat4::IDENTITY), "switching off restores native bytes");
    let tilted = render(true, eye, 255, Mat4::from_rotation_x(0.7));
    assert!(enhanced.iter().zip(&tilted).all(|(&a, &b)| a.abs_diff(b) <= 1), "rotating surface and camera together preserves Fresnel response");
    let grazing = render(true, Vec3::new(0.0, -100.0, 3.0), 255, Mat4::IDENTITY);
    let energy = |image: &[u8]| image.chunks_exact(4).map(|p| u64::from(p[0])).sum::<u64>();
    assert!(energy(&grazing) > energy(&enhanced), "grazing wet surfaces reflect more");
    assert!(render(false, eye, 0, Mat4::IDENTITY) == render(true, eye, 0, Mat4::IDENTITY), "zero authored mask leaves base untouched");
    let contrast = |image: &[u8]| image.chunks_exact(4).map(|p| p[0]).max().unwrap() - image.chunks_exact(4).map(|p| p[0]).min().unwrap();
    assert!(contrast(&enhanced) < contrast(&native), "filter reduces checkerboard aliasing");
}


#[test]
#[ignore = "requires a GPU adapter; run serially with --ignored"]
fn environment_capture_enhanced_detail_and_native_restore() {
    let _globals = crate::qol::test_globals();
    let gpu = pollster::block_on(Gpu::new(None, wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()))).unwrap();
    let mut world = World::default();
    world.solids.push(ob_formats::formats::solid_data::Solid {
        name: "capture fixture".into(), hash: 1,
        bbox_min: [-1.0, -1.0, -1.0], bbox_max: [1.0, 1.0, 1.0],
        textures: vec![], normals: vec![], light_materials: vec![],
        vertices: [[0.0, -1.0, -1.0], [0.0, 1.0, -1.0], [0.0, 0.0, 1.0]].into_iter()
            .map(|position| Vertex { position, color: [255; 4], uv: [0.0; 2] }).collect(),
        indices: vec![0, 1, 2, 2, 1, 0],
        materials: vec![ob_formats::formats::solid_data::Material { texture_slot: 0, light_material: 255, first_index: 0, index_count: 6, flags: 0 }],
        mesh_flags: 0, markers: vec![], light_markers: vec![],
    });
    world.placements.push(ob_assets::world::Placement {
        solid: 0, mid_solid: Some(0), low_solid: None,
        transform: Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)),
        section: 1, flags: 0x60, cull_radius: 1.0,
    });
    // A second, native-visible prop makes restoration a non-black image check.
    world.placements.push(ob_assets::world::Placement {
        solid: 0, mid_solid: Some(0), low_solid: Some(0),
        transform: Mat4::from_translation(Vec3::new(10.0, 4.0, 0.0)),
        section: 1, flags: 0x60, cull_radius: 2.0,
    });
    let mut renderer = WorldRenderer::new(&gpu, &world, wgpu::TextureFormat::Rgba8Unorm, &crate::render::RenderOptions::in_force());
    // A readable six-layer capture replaces only this fixture's render targets.
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("capture regression"), size: wgpu::Extent3d { width: ENV_SIZE, height: ENV_SIZE, depth_or_array_layers: 6 },
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: REFLECTION_FORMAT, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[],
    });
    let core = std::sync::Arc::get_mut(&mut renderer.core).unwrap();
    core.env.faces = (0..6).map(|i| target.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2), base_array_layer: i, array_layer_count: Some(1), ..Default::default()
    })).collect();
    if let Some(m) = &mut core.env_multiview {
        m.color = target.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
    }
    let camera = Camera::looking_at(Vec3::ZERO, Vec3::Y);
    let params = FrameParams { camera: &camera, aspect: 1.0, visible_sections: None, far_sections: None,
        fog: None, time: 0.0, road_reflections: false, road_reflection_plane: None, sky: SkyFrame::default(), reversed: false,
        headlight_pools: &[], reflection_glows: &[], display: display::Display::ALL, opts: &crate::render::RenderOptions::in_force(), rear_view: None, occluders: &[] };
    let mut frames = Vec::new();
    for enhanced in [false, true, false] {
        ob_settings::qol::Enhancements { enhanced_reflections: enhanced, ..Default::default() }.apply();
        let plan = renderer.plan_environment(&gpu, Vec3::ZERO, (Vec3::X, -Vec3::Z, Vec3::Y), &FrameParams { opts: &crate::render::RenderOptions::in_force(), ..params }, [true; 6], true);
        assert_eq!(plan.lod, if enhanced { MAIN_LOD } else { LOW_LOD });
        let expected_size = if enhanced { MAIN_MIN_SIZE } else { LOW_LOD_MIN_SIZE };
        assert!(plan.faces.iter().all(|(_, face)| face.min_size == expected_size), "enhanced face culling follows main-view detail");
        // A UI toggle after planning must not change asynchronous recording.
        ob_settings::qol::Enhancements::default().apply();
        let groups = renderer.core.kept_groups(&plan.visible, &plan.cube, WorldView::Environment, false, false, None, plan.lod);
        assert_eq!(groups.len(), 1 + usize::from(enhanced), "main-only prop is present only in enhanced capture");
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        renderer.core.record_environment(&mut encoder, &plan);
        gpu.queue.submit([encoder.finish()]);
        frames.push(read_back(&gpu, &target, ENV_SIZE, ENV_SIZE));
    }
    assert_eq!(frames[0], frames[2], "native capture restored byte-for-byte");
    let visible_pixels = |frame: &[u8]| frame.chunks_exact(4).filter(|p| p[..3] != [0; 3]).count();
    assert!(visible_pixels(&frames[0]) > 20, "native-visible prop must render");
    assert!(visible_pixels(&frames[1]) > visible_pixels(&frames[0]) + 20, "enhanced main-only prop must reach captured pixels");
    println!("capture pixels native={} enhanced={}, multiview={}", visible_pixels(&frames[0]), visible_pixels(&frames[1]), renderer.core.env_multiview.is_some());
    if let Some(directory) = crate::render::debug_env::nfsu2_capture_fixture_dir() {
        for (name, pixels) in ["native", "enhanced", "restored"].into_iter().zip(&frames) {
            image::save_buffer(std::path::Path::new(&directory).join(format!("{name}.png")), pixels, ENV_SIZE, ENV_SIZE, image::ColorType::Rgba8).unwrap();
        }
    }
    // Camera rotation must not change the coordinate frame of retained faces.
    ob_settings::qol::Enhancements { enhanced_reflections: true, ..Default::default() }.apply();
    let capture = |renderer: &mut WorldRenderer, centre, axes, faces| {
        let plan = renderer.plan_environment(&gpu, centre, axes, &FrameParams { opts: &crate::render::RenderOptions::in_force(), ..params }, faces, true);
        let count = plan.faces.len();
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        renderer.core.record_environment(&mut encoder, &plan);
        gpu.queue.submit([encoder.finish()]);
        (count, read_back(&gpu, &target, ENV_SIZE, ENV_SIZE))
    };
    let axes = (Vec3::X, -Vec3::Z, Vec3::Y);
    let (count, before) = capture(&mut renderer, Vec3::ZERO, axes, [true, false, false, false, false, false]);
    assert_eq!(count, 6, "basis transition refreshes all retained faces");
    let turn = glam::Quat::from_rotation_z(1.1) * glam::Quat::from_rotation_x(0.4);
    let rotated = (turn * axes.0, turn * axes.1, turn * axes.2);
    let (count, after) = capture(&mut renderer, Vec3::ZERO, rotated, [true, false, false, false, false, false]);
    assert_eq!(count, 1, "ordinary enhanced frames preserve the selected face budget");
    assert_eq!(before, after, "camera yaw/pitch cannot rotate a partial face away from older faces");
    let (_, moved) = capture(&mut renderer, Vec3::new(0.0, 0.75, 0.0), rotated, [true, false, false, false, false, false]);
    let (_, moved_full) = capture(&mut renderer, Vec3::new(0.0, 0.75, 0.0), axes, [true; 6]);
    assert_eq!(moved, moved_full, "updated face at a translated capture centre matches a full capture independently of camera axes");
    ob_settings::qol::Enhancements::default().apply();
    let (count, restored) = capture(&mut renderer, Vec3::ZERO, axes, [true, false, false, false, false, false]);
    assert_eq!(count, 6, "return to native replaces world-oriented faces");
    assert_eq!(restored, frames[0], "partial update on toggle restores native image exactly");
    for lod_b in [false, true] {
        let mut params = FrameParams { display: display::Display { world_lod_b: lod_b, ..display::Display::ALL }, ..params };
        ob_settings::qol::Enhancements { enhanced_reflections: true, detail_distance: 300, ..Default::default() }.apply();
        let plan = renderer.plan_environment(&gpu, Vec3::ZERO, (Vec3::X, -Vec3::Z, Vec3::Y), &FrameParams { opts: &crate::render::RenderOptions::in_force(), ..params }, [true; 6], true);
        assert_eq!(plan.lod, if lod_b { MAIN_LOD_B } else { MAIN_LOD });
        assert!(plan.faces.iter().all(|(_, face)| face.min_size == MAIN_MIN_SIZE / 3.0));
        params.display.env_world = false;
        let plan = renderer.plan_environment(&gpu, Vec3::ZERO, (Vec3::X, -Vec3::Z, Vec3::Y), &FrameParams { opts: &crate::render::RenderOptions::in_force(), ..params }, [true; 6], false);
        assert!(plan.faces.is_empty());
        assert_eq!(plan.cleared, (0..6).collect::<Vec<_>>());
    }
    ob_settings::qol::Enhancements { enhanced_reflections: true, car_reflection: 256, ..Default::default() }.apply();
    assert!(renderer.sync_environment_size(&gpu, &crate::render::RenderOptions::in_force()));
    let plan = renderer.plan_environment(&gpu, Vec3::ZERO, axes, &FrameParams { opts: &crate::render::RenderOptions::in_force(), ..params }, [true, false, false, false, false, false], true);
    assert_eq!(plan.faces.len(), 6, "new enhanced cube storage initializes every face");
    let plan = renderer.plan_environment(&gpu, Vec3::ZERO, axes, &FrameParams { opts: &crate::render::RenderOptions::in_force(), ..params }, [true, false, false, false, false, false], true);
    assert_eq!(plan.faces.len(), 1, "size transition does not permanently override the update budget");
    ob_settings::qol::Enhancements::default().apply();
}

#[test]
#[ignore = "requires original assets and a GPU; run serially"]
fn car_dynamic_cube_lookup_and_static_frontend_convention() {
    let _globals = crate::qol::test_globals();
    let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
    let car = ob_assets::car::Car::load(&ob_core::game_root(), "RX8").unwrap();
    let mut renderer = car::CarRenderer::new(&gpu, &car, wgpu::TextureFormat::Rgba8Unorm, &crate::render::RenderOptions::in_force());
    let cube = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("asymmetric cube fixture"), size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 6 },
        mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
    });
    let colors: [[u8; 4]; 6] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 0, 255], [255, 0, 255, 255], [0, 255, 255, 255]];
    gpu.queue.write_texture(cube.as_image_copy(), bytemuck::cast_slice(&colors), wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4), rows_per_image: Some(1) }, cube.size());
    let cube = cube.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::Cube), ..Default::default() });
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: None, size: wgpu::Extent3d { width: 320, height: 240, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1,
        dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[],
    });
    let color = target.create_view(&Default::default());
    let depth = create_depth(&gpu, 320, 240);
    let camera = Camera::looking_at(Vec3::new(4.0, -6.0, 2.5), Vec3::new(0.0, 0.0, 0.5));
    let lighting = lighting::CarLighting::frontend(&lighting::DEFAULT_RIG, &camera, Mat4::IDENTITY);
    let render = |renderer: &mut car::CarRenderer, enhanced, dynamic, view| {
        ob_settings::qol::Enhancements { enhanced_reflections: enhanced, ..Default::default() }.apply();
        if dynamic { renderer.set_world_environment(&gpu, &cube); } else { renderer.set_environment(&gpu, &cube); }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None, color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &color, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }), timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
        }
        renderer.render(&gpu, &mut encoder, &color, &depth, camera.view_projection(4.0/3.0), view, &lighting, Mat4::IDENTITY, &[ob_assets::car::WheelPose::default(); 4], &crate::render::RenderOptions::in_force());
        gpu.queue.submit([encoder.finish()]);
        read_back(&gpu, &target, 320, 240)
    };
    let view = camera.view();
    let rotated = Mat4::from_rotation_y(1.2) * view;
    let native = render(&mut renderer, false, false, view);
    assert_eq!(native, render(&mut renderer, false, true, view), "native dynamic binding keeps original lookup");
    let enhanced = render(&mut renderer, true, true, view);
    assert_eq!(enhanced, render(&mut renderer, true, true, rotated), "dynamic enhanced lookup is independent of camera basis supplied to cube lookup");
    let static_image = render(&mut renderer, true, false, view);
    assert_ne!(static_image, render(&mut renderer, true, false, rotated), "static frontend cubes retain camera-relative lookup even when rebinding same texture");
    assert_eq!(native, render(&mut renderer, false, true, view), "native restore is byte exact");
    assert!(enhanced.chunks_exact(4).filter(|p| p[..3] != [0; 3]).count() > 1000);
    if let Some(directory) = crate::render::debug_env::nfsu2_capture_fixture_dir() {
        for (name, pixels) in [("car-native", native), ("car-world", enhanced), ("car-static", static_image)] {
            image::save_buffer(std::path::Path::new(&directory).join(format!("{name}.png")), &pixels, 320, 240, image::ColorType::Rgba8).unwrap();
        }
    }
    ob_settings::qol::Enhancements::default().apply();
}

#[test]
fn local_road_plane_transform_preserves_receiver_and_mirrors_height() {
    for height in [-12.0, 0.0, 5.0, 100.0] {
        let mirror = road_plane_matrix(height);
        let receiver = Vec3::new(3.0, -7.0, height);
        assert_eq!(mirror.transform_point3(receiver), receiver);
        assert_eq!(mirror.transform_point3(receiver + Vec3::Z * 3.0), receiver - Vec3::Z * 3.0);
        assert_eq!(mirror * mirror, Mat4::IDENTITY);
    }
}

#[test]
#[ignore = "requires a GPU; run serially"]
fn road_planar_capture_geometry_effects_and_native_fallback() {
    let _globals = crate::qol::test_globals();
    let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
    let camera = Camera::looking_at(Vec3::new(0.0, -5.0, 8.0), Vec3::new(0.0, 8.0, 5.0));
    // Exact 90-degree rotation mixes local Y/Z: negating only m22 cannot
    // reflect this placement, while baked null-transform geometry must agree.
    let transform = Mat4::from_cols(Vec3::X.extend(0.0), Vec3::Z.extend(0.0), (-Vec3::Y).extend(0.0), Vec3::new(0.0, 8.0, 5.0).extend(1.0));
    let local = [Vec3::new(-1.0, 1.0, 0.0), Vec3::new(1.0, 1.0, 0.0), Vec3::new(0.0, 3.0, 0.0)];
    let make = |transformed, offset: f32| {
        let vertices: Vec<Vertex> = local.into_iter().map(|p| Vertex {
            position: if transformed { p.to_array() } else { (transform.transform_point3(p) + Vec3::Z * offset).to_array() }, color: [255; 4], uv: [0.0; 2],
        }).collect();
        let min = vertices.iter().fold(Vec3::splat(f32::INFINITY), |v, p| v.min(Vec3::from(p.position)));
        let max = vertices.iter().fold(Vec3::splat(f32::NEG_INFINITY), |v, p| v.max(Vec3::from(p.position)));
        let mut world = World::default();
        world.solids.push(ob_formats::formats::solid_data::Solid {
            name: "planar capture fixture".into(), hash: 1, bbox_min: min.to_array(), bbox_max: max.to_array(),
            textures: vec![], normals: vec![], light_materials: vec![], vertices, indices: vec![0, 1, 2, 2, 1, 0],
            materials: vec![ob_formats::formats::solid_data::Material { texture_slot: 0, light_material: 255, first_index: 0, index_count: 6, flags: MESH_FLAG_REFLECTIVE }],
            mesh_flags: MESH_FLAG_REFLECTIVE, markers: vec![], light_markers: vec![],
        });
        world.placements.push(ob_assets::world::Placement {
            solid: 0, mid_solid: Some(0), low_solid: Some(0), transform: if transformed { transform } else { Mat4::IDENTITY },
            section: 1, flags: 0x60 | if transformed { 0 } else { NO_MATRIX_FLAG }, cull_radius: 0.0,
        });
        WorldRenderer::new(&gpu, &world, wgpu::TextureFormat::Rgba8Unorm, &crate::render::RenderOptions::in_force())
    };
    let pools = [HeadlightPool { transform: Mat4::from_translation(Vec3::new(-13.0, 8.0, 3.0)), color: [80, 100, 120] }];
    let glows = [ob_assets::particles::Quad { texture: 0, corners: [Vec3::new(-1.0, 8.0, 1.0), Vec3::new(1.0, 8.0, 1.0), Vec3::new(1.0, 8.0, 3.0), Vec3::new(-1.0, 8.0, 3.0)], uv: [[0.0; 2]; 4], rgba: [80, 100, 120, 255] }];
    let render = |renderer: &mut WorldRenderer, enhanced, height: Option<f32>, effects| {
        ob_settings::qol::Enhancements { enhanced_reflections: enhanced, ..Default::default() }.apply();
        let params = FrameParams { camera: &camera, aspect: 4.0/3.0, visible_sections: None, far_sections: None, fog: None, time: 0.0,
            road_reflections: true, road_reflection_plane: height.map(RoadPlane::level), sky: SkyFrame::default(), reversed: false,
            headlight_pools: if effects == 1 { &pools } else { &[] }, reflection_glows: if effects == 2 { &glows } else { &[] }, display: display::Display::ALL, opts: &crate::render::RenderOptions::in_force(), rear_view: None, occluders: &[] };
        let plan = renderer.plan_views(&gpu, &params);
        let (cull, color, depth) = plan.reflection.as_ref().expect("reflective fixture requests capture");
        if enhanced && height.is_some_and(f32::is_finite) {
            assert!(!cull.mirrored, "planar culling uses original geometry bounds");
            assert_eq!(cull.eye.z, 2.0 * height.unwrap() - camera.position.z);
            assert_eq!(cull.forward.z, -camera.forward().z);
        }
        let order = renderer.group_order(&renderer.kept_groups(&plan.visible, cull, WorldView::RoadReflection, false, false, None, plan.reflection_lod));
        if effects != 0 { assert!(order.is_empty(), "effect fixture excludes scenery"); }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let view = if cull.mirrored { WorldView::RoadReflection } else { WorldView::PlanarRoadReflection };
        renderer.draw_pass(&mut encoder, color, depth, wgpu::Color::BLACK, &renderer.reflection_frame.1, &renderer.no_reflection, &order, 0.0, None, view, (plan.pool_count, plan.reflection_glow_count));
        gpu.queue.submit([encoder.finish()]);
        let (target, (w, h)) = renderer.reflection_image().unwrap();
        read_back(&gpu, target, w, h)
    };
    let mut transformed = make(true, 0.0);
    let mut baked = make(false, 0.0);
    let native = render(&mut baked, false, Some(5.0), 0);
    let aligned = render(&mut baked, true, Some(5.0), 0);
    assert_eq!(aligned, render(&mut transformed, true, Some(5.0), 0), "transformed and null-transform copies of identical world geometry align");
    assert_ne!(native, aligned, "plane capture corrects native unmirrored null-transform geometry");
    assert_eq!(native, render(&mut baked, false, Some(5.0), 0), "native restoration is byte exact");
    assert_eq!(native, render(&mut baked, true, None, 0), "frontend/missing-ground fallback keeps native capture geometry");
    assert_eq!(native, render(&mut baked, true, Some(f32::NAN), 0), "invalid ground height cannot contaminate capture matrix");
    let lit = |image: &[u8]| image.chunks_exact(4).filter(|p| p[..3] != [0; 3]).count();
    assert!(lit(&aligned) > 20, "aligned scenery must reach the capture");
    let expected = camera.view_projection(4.0/3.0).project_point3(road_plane_matrix(5.0).transform_point3(Vec3::new(0.0, 8.0, 20.0/3.0)));
    let expected_y = (0.5 - expected.y * 0.5) * 240.0;
    let mean_y = aligned.chunks_exact(4).enumerate().filter(|(_, p)| p[..3] != [0; 3]).map(|(i, _)| (i / 320) as f32).sum::<f32>() / lit(&aligned) as f32;
    assert!((mean_y - expected_y).abs() < 4.0, "reflection lies at geometrically projected road-plane location: {mean_y} vs {expected_y}");
    let mut below = make(false, -4.0);
    assert!(lit(&render(&mut below, false, Some(5.0), 0)) > 20);
    assert_eq!(lit(&render(&mut below, true, Some(5.0), 0)), 0, "below-plane geometry cannot occlude reflected scenery");
    // Isolate the actual effect draw paths: no scenery, existing texture slot,
    // below-plane glow and pool coordinates that would be clipped/double-mirrored.
    let core = std::sync::Arc::get_mut(&mut baked.core).unwrap();
    core.section_groups.iter_mut().for_each(Vec::clear);
    core.pool_texture = Some((0, PipelineKey { effect: Effect::NoFog, blend: Blend::Additive, alpha_test: false }));
    core.reflection_glow_texture = core.pool_texture;
    for effects in [1, 2] {
        let original = render(&mut baked, false, Some(5.0), effects);
        assert!(lit(&original) > 20, "effect fixture must be visible ({effects})");
        assert!(original == render(&mut baked, true, Some(5.0), effects), "authored effect placement survives planar scenery capture ({effects})");
    }
    if let Some(directory) = crate::render::debug_env::nfsu2_capture_fixture_dir() {
        for (name, pixels) in [("road-native", native), ("road-planar", aligned)] {
            image::save_buffer(std::path::Path::new(&directory).join(format!("{name}.png")), &pixels, 320, 240, image::ColorType::Rgba8).unwrap();
        }
    }
    ob_settings::qol::Enhancements::default().apply();
}

/// Scenery flag 0x0400 (the road and terrain pieces, the walls beside the road among them) keeps an
/// instance out of the native road reflection only; Enhanced Reflections' planar capture takes it
/// (its upright faces, `Effect::PlanarUpright`): without the walls the buildings behind them showed
/// on the road (#1076).
#[test]
fn planar_capture_keeps_the_walls_the_native_reflection_leaves_out() {
    for reversed in [false, true] {
        assert!(WorldView::RoadReflection.culls(0x0560, reversed));
        assert!(!WorldView::PlanarRoadReflection.culls(0x0560, reversed));
        assert!(!WorldView::RoadReflection.culls(0x0160, reversed));
        assert!(!WorldView::PlanarRoadReflection.culls(0x0160, reversed));
    }
}

/// The same drawn (#1076): of a piece with flag 0x0400 the planar capture holds an upright wall and
/// not a level slab above the plane (the ground, which the mirrored eye would see from below); the
/// native capture holds neither; without the flag the planar capture holds both.
#[test]
#[ignore = "requires a GPU; run serially"]
fn planar_capture_draws_upright_faces_of_unreflected_pieces() {
    let _globals = crate::qol::test_globals();
    let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
    let camera = Camera::looking_at(Vec3::new(0.0, -5.0, 8.0), Vec3::new(0.0, 8.0, 5.0));
    let wall = [Vec3::new(-2.0, 8.0, 5.5), Vec3::new(2.0, 8.0, 5.5), Vec3::new(0.0, 8.0, 8.0)];
    let slab = [Vec3::new(-2.0, 6.0, 6.0), Vec3::new(2.0, 6.0, 6.0), Vec3::new(0.0, 12.0, 6.0)];
    let lit = |corners: [Vec3; 3], flags: u16, enhanced: bool| {
        let vertices: Vec<Vertex> = corners.iter().map(|p| Vertex { position: p.to_array(), color: [255; 4], uv: [0.0; 2] }).collect();
        let min = corners.iter().fold(Vec3::splat(f32::INFINITY), |v, &p| v.min(p));
        let max = corners.iter().fold(Vec3::splat(f32::NEG_INFINITY), |v, &p| v.max(p));
        let mut world = World::default();
        world.solids.push(ob_formats::formats::solid_data::Solid {
            name: "upright fixture".into(), hash: 1, bbox_min: min.to_array(), bbox_max: max.to_array(),
            textures: vec![], normals: vec![], light_materials: vec![], vertices, indices: vec![0, 1, 2, 2, 1, 0],
            materials: vec![ob_formats::formats::solid_data::Material { texture_slot: 0, light_material: 255, first_index: 0, index_count: 6, flags: MESH_FLAG_REFLECTIVE }],
            mesh_flags: MESH_FLAG_REFLECTIVE, markers: vec![], light_markers: vec![],
        });
        world.placements.push(ob_assets::world::Placement {
            solid: 0, mid_solid: Some(0), low_solid: Some(0), transform: Mat4::IDENTITY, section: 1, flags, cull_radius: 0.0,
        });
        ob_settings::qol::Enhancements { enhanced_reflections: enhanced, ..Default::default() }.apply();
        let mut renderer = WorldRenderer::new(&gpu, &world, wgpu::TextureFormat::Rgba8Unorm, &crate::render::RenderOptions::in_force());
        let params = FrameParams { camera: &camera, aspect: 4.0/3.0, visible_sections: None, far_sections: None, fog: None, time: 0.0,
            road_reflections: true, road_reflection_plane: Some(RoadPlane::level(5.0)), sky: SkyFrame::default(), reversed: false,
            headlight_pools: &[], reflection_glows: &[], display: display::Display::ALL, opts: &crate::render::RenderOptions::in_force(), rear_view: None, occluders: &[] };
        let plan = renderer.plan_views(&gpu, &params);
        let (cull, color, depth) = plan.reflection.as_ref().expect("reflective fixture requests capture");
        let view = if cull.mirrored { WorldView::RoadReflection } else { WorldView::PlanarRoadReflection };
        let order = renderer.group_order(&renderer.kept_groups(&plan.visible, cull, view, false, false, None, plan.reflection_lod));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        renderer.draw_pass(&mut encoder, color, depth, wgpu::Color::BLACK, &renderer.reflection_frame.1, &renderer.no_reflection, &order, 0.0, None, view, (0, 0));
        gpu.queue.submit([encoder.finish()]);
        let (target, (w, h)) = renderer.reflection_image().unwrap();
        read_back(&gpu, target, w, h).chunks_exact(4).filter(|p| p[..3] != [0; 3]).count()
    };
    let (kept, left_out) = (0x60 | NO_MATRIX_FLAG, 0x60 | NO_MATRIX_FLAG | NOT_REFLECTED_FLAG);
    assert!(lit(wall, kept, true) > 100 && lit(slab, kept, true) > 100, "both are in view of the mirrored eye");
    assert_eq!(lit(wall, left_out, true), lit(wall, kept, true), "the wall is in the planar capture whole");
    assert_eq!(lit(slab, left_out, true), 0, "the ground is not");
    assert_eq!((lit(wall, left_out, false), lit(slab, left_out, false)), (0, 0), "native: neither");
    ob_settings::qol::Enhancements::default().apply();
}

/// The GPS arrow must not be visible in the
/// reflections (docs/notes/graphics/reflections.md "The GPS arrow kept out of reflections"): MARKER_GPS_AID goes in with flags 0 to the views
/// (`World::add_gps_aid`: HIDDEN_FLAG only, which the views test per
/// instance), so the road reflection (planar or native), the cube and the
/// rear-view mirror cull it (their 0x40) and only the main view draws it,
/// as the game draws it in the player's view alone (0x631767).
#[test]
fn gps_aid_is_drawn_in_the_main_view_only() {
    let flags = ob_assets::world::HIDDEN_FLAG & VIEW_FLAGS;
    assert_eq!(flags, 0);
    for reversed in [false, true] {
        assert!(!WorldView::Main.culls(flags, reversed));
        for view in [WorldView::RoadReflection, WorldView::PlanarRoadReflection, WorldView::Environment, WorldView::RearView] {
            assert!(view.culls(flags, reversed), "{view:?} reversed {reversed}");
        }
    }
}

/// The overlays' draws (the SSR mask's flag): every draw of the groups of
/// the placements' slots, ascending, once each; none for no placement.
#[test]
fn overlay_draws_are_the_placements_group_draws() {
    let placement_slots = vec![vec![0], vec![1, 2], vec![3]];
    let slot_group = vec![0, 1, 1, 2];
    let group_draws = vec![vec![0, 1], vec![4, 2], vec![3]];
    assert_eq!(overlay_draws([1], &placement_slots, &slot_group, &group_draws), vec![2, 4]);
    assert_eq!(overlay_draws([2, 0], &placement_slots, &slot_group, &group_draws), vec![0, 1, 3]);
    assert!(overlay_draws(None, &placement_slots, &slot_group, &group_draws).is_empty());
    assert!(overlay_draws([9], &placement_slots, &slot_group, &group_draws).is_empty());
}

/// Enhanced Reflections' plane (`planar_screen`, world_reflect_enh.wgsl), its arithmetic on the CPU:
/// the capture's view depth recovered from the main view's matrix (reversed or not, jittered, with
/// the game's field of view), and a level receiver on the plane keeping its own pixel along the ray.
#[test]
fn planar_lookup_reads_the_capture_depth_from_the_main_matrix() {
    let mut camera = ob_core::draw::camera::Camera::new(Vec3::new(10.0, -4.0, 7.0), 0.3, -0.12);
    camera.game_fov = Some(1.1);
    camera.near = 0.25;
    camera.far = 3000.0;
    camera.jitter = glam::Vec2::new(0.0007, -0.0004);
    let aspect = 16.0 / 9.0;
    let capture = camera.view_projection(aspect);
    let h = 6.5;
    let mirror = road_plane_matrix(h);
    for reversed in [false, true] {
        let main = camera.view_projection_depth(aspect, reversed);
        // As the shader: rows of the main matrix, the reversed z row turned back.
        let row = |i: usize| glam::Vec4::new(main.x_axis[i], main.y_axis[i], main.z_axis[i], main.w_axis[i]);
        let row_w = row(3);
        let row_z = if reversed { row_w - row(2) } else { row(2) };
        let a = -row_z.truncate().dot(row_w.truncate()) / row_w.truncate().length_squared();
        let b = row_z.w + a * row_w.w;
        for x in [Vec3::new(14.0, 30.0, 9.0), Vec3::new(-20.0, 120.0, 2.0), Vec3::new(12.0, 3.0, 6.6)] {
            // The capture holds the mirrored world through the unreversed projection.
            let c = capture * mirror.transform_point3(x).extend(1.0);
            let d = c.z / c.w;
            // The main matrix's w row is the capture's.
            let w = (main * mirror.transform_point3(x).extend(1.0)).w;
            assert!((b / (d + a) - c.w).abs() < 1e-3 * c.w, "{reversed} {x}: {} vs {}", b / (d + a), c.w);
            assert!((w - c.w).abs() < 1e-4 * c.w);
        }
        // A level receiver on the plane: the mirrored ray stays on its own pixel.
        let p = Vec3::new(13.0, 25.0, h);
        let v = (p - camera.position).normalize();
        let r = v - 2.0 * v.dot(Vec3::Z) * Vec3::Z;
        let c0 = main * Vec3::new(p.x, p.y, 2.0 * h - p.z).extend(1.0);
        let c1 = main * Vec3::new(r.x, r.y, -r.z).extend(0.0);
        let screen = |c: glam::Vec4| glam::Vec2::new(c.x, c.y) / c.w;
        for s in [0.5, 5.0, 40.0, 160.0] {
            assert!((screen(c0 + c1 * s) - screen(c0)).length() < 1e-5);
        }
    }
}

/// Enhanced Reflections' plane on hills (#1076, docs/notes/graphics/reflections.md "Hills"): the plane goes
/// down to the lowest road ahead, so the capture holds what stands on a road below the player.
#[test]
fn road_plane_follows_the_road_ahead_down_and_ignores_bridges() {
    let forward = Vec3::new(0.0, 1.0, -0.2);
    let origin = Vec3::new(5.0, 10.0, 20.5);
    // A flat road: the plane stays at the road under the player, the profile level.
    let flat = RoadPlane::along(origin, 20.0, forward, |_| Some(20.0));
    assert_eq!(flat.height, 20.0);
    let profile = flat.profile.expect("a profile on a road");
    assert_eq!(profile.count, ROAD_PROFILE_AT.len());
    assert!(profile.heights.iter().all(|&h| h == 20.0));
    assert!((profile.angle - std::f32::consts::FRAC_PI_2).abs() < 1e-6);
    // Down a 10 % hill (the road under the player at 20 m): the mirror stays at the road under the
    // player, so the road around the car keeps the capture's own pixel (#1076: a plane lowered to
    // the road far ahead mirrored the near road's rays off the capture, onto distant scenery). The
    // clip follows the road down instead, half a metre below it, so the walls standing on the road
    // ahead stay in the capture.
    let hill = |p: Vec3| Some(20.0 - 0.1 * (p.y - 10.0).max(0.0));
    let down = RoadPlane::along(origin, 20.0, forward, hill);
    assert_eq!(down.height, 20.0);
    assert_eq!(down.clip_height(glam::Vec2::new(5.0, 10.0)), 20.0);
    assert_eq!(down.clip_height(glam::Vec2::new(5.0, 5.0)), 20.0, "behind the player");
    assert_eq!(down.clip_height(glam::Vec2::new(5.0, 11.0)), 20.0, "a drop under 0.25 m");
    let at = |y: f32| down.clip_height(glam::Vec2::new(-3.0, y));
    assert!((at(50.0) - (16.0 - 0.5)).abs() < 1e-4, "{}", at(50.0));
    assert!((at(100.0) - (11.0 - 0.5)).abs() < 1e-4, "{}", at(100.0));
    assert!((at(500.0) - (11.0 - 0.5)).abs() < 1e-4, "past the profile: its last road");
    // Continuous from the plane: between 0.25 and 0.625 m of drop it eases down to 0.5 m below.
    let mut last = 20.0;
    for k in 0..200 {
        let c = at(10.0 + 0.05 * k as f32);
        assert!(c <= last + 1e-5 && last - c < 0.02, "{k}: {last} -> {c}");
        last = c;
    }
    // Up a hill the clip stays at the plane.
    let up = RoadPlane::along(origin, 20.0, forward, |p| Some(20.0 + 0.1 * (p.y - 10.0).max(0.0)));
    assert_eq!(up.clip_height(glam::Vec2::new(5.0, 60.0)), 20.0);
    // A small drop ahead keeps the clip at the plane (its level receivers keep their own pixel).
    let dip = RoadPlane::along(origin, 20.0, forward, |p| Some(if p.y > 40.0 { 19.9 } else { 20.0 }));
    assert_eq!(dip.height, 20.0);
    assert_eq!(dip.clip_height(glam::Vec2::new(5.0, 60.0)), 20.0);
    // A bridge 8 m over the road ahead is above where each sample asks from: not taken.
    let bridge = |p: Vec3| Some(if (30.0..50.0).contains(&p.y) && p.z > 28.0 { 28.0 } else { 20.0 });
    let under = RoadPlane::along(origin, 20.0, forward, bridge);
    assert!(under.profile.unwrap().heights.iter().all(|&h| h == 20.0));
    // A road 12 m below past an edge (another road, not this one going down): the profile ends there.
    let edge = RoadPlane::along(origin, 20.0, forward, |p| Some(if p.y > 35.0 { 8.0 } else { 20.0 }));
    let p = edge.profile.unwrap();
    assert_eq!(edge.height, 20.0);
    assert!(ROAD_PROFILE_AT[p.count - 1] <= 25.0 && p.count >= 2, "{p:?}");
    // No direction along the ground (looking straight down) or no road: a level plane, no profile.
    assert_eq!(RoadPlane::along(origin, 20.0, -Vec3::Z, hill), RoadPlane::level(20.0));
    assert!(RoadPlane::along(origin, 20.0, forward, |_| None).profile.is_none());
}

/// A hill's road is drawn in flat triangles. With each triangle's own tilt, the reflected ray turned by
/// twice the step between two triangles' tilts at every edge, and the planar lookup jumped there: a tear
/// across the road, moving as the car drove (#1076). With the road's profile the lookup runs smoothly
/// over the edges. The capture encodes its own v (green over red), so the output shows the lookup.
#[test]
#[ignore = "requires a GPU adapter; run serially with --ignored"]
fn planar_lookup_runs_smoothly_over_a_hills_triangles() {
    let _globals = crate::qol::test_globals();
    let gpu = pollster::block_on(Gpu::new(None, wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle()))).unwrap();
    let shared = WorldShared::new(None, gpu.build_tag());
    let mode = shared.mode(&gpu.device, false, false);
    let key = PipelineKey { effect: Effect::Reflect, blend: Blend::None, alpha_test: false };
    let pipeline = make_pipeline(&gpu.device, &Default::default(), &mode.layout, &mode.shader, key, wgpu::TextureFormat::Rgba8Unorm, wgpu::ColorWrites::ALL, None,
        SceneMode { planar: true, ..SceneMode::NATIVE }, None, 0);
    let sampler = gpu.device.create_sampler(&wgpu::SamplerDescriptor { mag_filter: wgpu::FilterMode::Linear, min_filter: wgpu::FilterMode::Linear, ..Default::default() });
    const C: u32 = 256;
    let mut capture = Vec::new();
    for y in 0..C { for _ in 0..C { capture.extend([255, y as u8, 0, 255]); } }
    let capture_view = upload_rgba(&gpu, C, C, &capture);
    // The capture's depth: nothing in it (the ray goes to its direction at infinity).
    let reflection = bind_reflection(&gpu.device, &make_reflection_layout(&gpu.device), &capture_view, &create_depth(&gpu, C, C), &sampler);
    // The hill: z = 0.002 y², in triangles 4 m long (grades 0 … 0.24, 0.9 degrees apart).
    let hill = |y: f32| 0.002 * y * y;
    let mut corners = Vec::new();
    let mut y = 0.0;
    while y < 60.0 {
        let (a, b) = (Vec3::new(-6.0, y, hill(y)), Vec3::new(6.0, y, hill(y)));
        let (c, d) = (Vec3::new(6.0, y + 4.0, hill(y + 4.0)), Vec3::new(-6.0, y + 4.0, hill(y + 4.0)));
        corners.extend([a, b, c, a, c, d]);
        y += 4.0;
    }
    let vertices: Vec<Vertex> = corners.iter().map(|p| Vertex { position: p.to_array(), color: [255; 4], uv: [0.5; 2] }).collect();
    let vertices = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&vertices), usage: wgpu::BufferUsages::VERTEX });
    let instances = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::cast_slice(&Mat4::IDENTITY.to_cols_array()), usage: wgpu::BufferUsages::VERTEX });
    const W: u32 = 64;
    const H: u32 = 512;
    let target = gpu.device.create_texture(&wgpu::TextureDescriptor { label: None, size: wgpu::Extent3d { width: W, height: H, depth_or_array_layers: 1 }, mip_level_count: 1, sample_count: 1, dimension: wgpu::TextureDimension::D2, format: wgpu::TextureFormat::Rgba8Unorm, usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC, view_formats: &[] });
    let color = target.create_view(&Default::default());
    let depth = create_depth(&gpu, W, H);
    let lamp_placeholder = super::lamps::LampBindings::placeholder(&gpu.device);
    let material_view = upload_rgba(&gpu, 1, 1, &[0, 0, 0, 255]);
    let material = bind_world_texture(&gpu.device, &make_texture_layout(&gpu.device, "material", true), &sampler, &material_view, &Scroll::default());
    let camera = Camera::looking_at(Vec3::new(0.0, -3.0, 1.6), Vec3::new(0.0, 40.0, 2.0));
    let view_proj = camera.view_projection(W as f32 / H as f32);
    let render = |profile: Option<RoadProfile>| {
        let uniform = FrameUniform { view_proj: view_proj.to_cols_array_2d(), camera: camera.position.extend(1.0).to_array(), forward: camera.forward().extend(0.0).to_array(),
            fog_value: [0.0, 0.0, 1.0, 0.0], fog_color: [0.0; 4], clip: [2.0, 0.0, 0.0, 0.0], cull: [0.0; 4], headlight: [[0.0; 4]; 5], wet: [0.0; 4], lamps: [0.0; 4],
            cluster: [0.0; 4], cluster_near: [0.0; 4], road: profile.map_or([[0.0; 4]; 4], |p| p.uniform()) };
        let buffer = gpu.device.create_buffer_init(&wgpu::util::BufferInitDescriptor { label: None, contents: bytemuck::bytes_of(&uniform), usage: wgpu::BufferUsages::UNIFORM });
        let frame = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout: &frame_layout(&gpu.device), entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&material_view) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
        ].into_iter().chain(lamp_placeholder.entries()).collect::<Vec<_>>() });
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor { label: None, color_attachments: &[Some(wgpu::RenderPassColorAttachment { view: &color, depth_slice: None, resolve_target: None, ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store } })], depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment { view: &depth, depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }), stencil_ops: None }), timestamp_writes: None, occlusion_query_set: None, multiview_mask: None });
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &frame, &[]);
            pass.set_bind_group(1, &material, &[]);
            pass.set_bind_group(2, &reflection, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_vertex_buffer(1, instances.slice(..));
            pass.draw(0..corners.len() as u32, 0..1);
        }
        gpu.queue.submit([encoder.finish()]);
        let image = read_back(&gpu, &target, W, H);
        // The looked-up v down the middle column, where the road is drawn (red: the capture's).
        (0..H).filter_map(|row| {
            let p = &image[((row * W + W / 2) * 4) as usize..][..4];
            (p[0] > 32).then(|| (row, f32::from(p[1]) / f32::from(p[0]) * 255.0))
        }).collect::<Vec<_>>()
    };
    // The largest jump: a step between two neighbouring rows of the road against the median of the
    // six steps around it (the lookup's own run down the road, and the 8-bit rounding, cancel).
    let largest_step = |column: &[(u32, f32)]| {
        let steps: Vec<f32> = column.windows(2).map(|w| w[1].1 - w[0].1).collect();
        (3..steps.len().saturating_sub(3)).map(|i| {
            let mut around: Vec<f32> = steps[i - 3..i].iter().chain(&steps[i + 1..i + 4]).copied().collect();
            around.sort_by(f32::total_cmp);
            (steps[i] - 0.5 * (around[2] + around[3])).abs()
        }).fold(0.0, f32::max)
    };
    let faceted = render(None);
    let ground = |p: Vec3| Some(hill(p.y.max(0.0)));
    let plane = RoadPlane::along(Vec3::new(0.0, 0.0, 0.0), 0.0, camera.forward(), ground);
    let smooth = render(plane.profile);
    assert!(faceted.len() > H as usize / 3 && smooth.len() == faceted.len(), "the road covers the column: {} {}", faceted.len(), smooth.len());
    let (torn, even) = (largest_step(&faceted), largest_step(&smooth));
    eprintln!("largest row-to-row step of the lookup: triangles' own tilt {torn:.2}, the road's profile {even:.2}");
    assert!(torn > 8.0, "the fixture's triangles tear the lookup with their own tilt ({torn})");
    assert!(even < 0.4 * torn, "the profile's slope runs smoothly over the triangles' edges ({even} vs {torn})");
    ob_settings::qol::Enhancements::default().apply();
}
