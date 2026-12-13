//! VR through OpenXR (opt-in: the Cargo feature `vr` and the game's `--vr`; docs/playing/vr.md). Not the original: without
//! both, nothing here runs and the game opens its device as before ([`Gpu::ahead`]).
//!
//! Phase 1 (bring-up): the game's Vulkan instance and device are made *through* the OpenXR runtime
//! (`XR_KHR_vulkan_enable2`: `xrCreateVulkanInstanceKHR` / `xrCreateVulkanDeviceKHR`, on the GPU the runtime
//! names), then wrapped into wgpu through wgpu-hal's raw-handle entry points (`Instance::from_raw`,
//! `Adapter::device_from_raw`, `wgpu::Instance::from_hal`, `create_adapter_from_hal`, `create_device_from_hal`), so
//! the window, the renderer and a later headset swapchain all share one device. A session on that device runs its
//! frame loop on a thread of its own (`xr frames`). Phase 2 (cinema): the game's finished frame is copied each frame
//! into a texture ([`copy_frame`]), and the frame thread shows the latest one on a large screen ahead of the player
//! (an OpenXR quad layer). The game's simulation and drawing never wait on the headset.
//!
//! Any failure (no runtime, no headset, a refused extension or device) is one log line and the flat game.

use std::ffi::{CStr, c_char};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result, anyhow, bail};
use ash::vk::{self, Handle};
use openxr as xr;
use wgpu::hal;
use wgpu::hal::api::Vulkan;

use crate::render::core::gpu::Gpu;

/// The Vulkan version the instance asks for: wgpu-hal 30's own (`Instance::init` always asks for 1.3, and its
/// adapter then uses the GPU's 1.3 core features without their extensions). Asking for less caps what the device may
/// use below what wgpu-hal uses, and the driver loses the device (seen with 1.2: "driver implementation is at
/// fault" within seconds).
const VK_TARGET: (u32, u32) = (1, 3);

static REQUESTED: AtomicBool = AtomicBool::new(false);

/// The headset's session and its frame thread, alive until the process ends once made.
static RUNNING: OnceLock<Running> = OnceLock::new();

/// The session, for the game's thread to make the eyes' swapchains (`publish_eyes`).
static SESSION: OnceLock<xr::Session<xr::Vulkan>> = OnceLock::new();

/// `--vr`: make the game's device through OpenXR (before the device is opened, `shell::start_ahead`).
pub fn request() {
    REQUESTED.store(true, Ordering::Relaxed);
}

/// Whether `--vr` was given.
pub fn requested() -> bool {
    REQUESTED.load(Ordering::Relaxed)
}

/// Whether a headset session was made (the frame thread runs).
pub fn active() -> bool {
    RUNNING.get().is_some()
}

struct Running {
    _session: xr::Session<xr::Vulkan>,
    _thread: std::thread::JoinHandle<()>,
}

/// The game's [`Gpu`] made through the OpenXR runtime, with the headset's session started on it; its wgpu
/// instance is the one the window's surface is made from. Nothing is published yet ([`Gpu::publish`]).
pub(crate) fn open() -> Result<(wgpu::Instance, Gpu)> {
    let _t = ob_core::prof::span("xr open");
    // The OpenXR loader is linked in (the `static` feature): it finds the active runtime from the registry
    // (Meta's or SteamVR's, whichever was set active).
    let entry = xr::Entry::linked(&()).context("OpenXR loader")?;
    let available = entry.enumerate_extensions().context("OpenXR: listing the runtime's extensions")?;
    if !available.khr_vulkan_enable2 {
        bail!("the OpenXR runtime does not offer XR_KHR_vulkan_enable2 (Vulkan)");
    }
    let mut wanted = xr::ExtensionSet::default();
    wanted.khr_vulkan_enable2 = true;
    let version = ob_core::build_info::version_line();
    let instance = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: "Overbright",
                application_version: 0,
                engine_name: "Overbright",
                engine_version: 0,
                api_version: xr::Version::new(1, 0, 0),
            },
            &wanted,
            &[],
            &(),
        )
        .context("OpenXR: no runtime (is one set active, Meta Quest Link or SteamVR?)")?;
    let props = instance.properties().context("OpenXR: runtime properties")?;
    log::info!(
        "VR: OpenXR runtime {} {}.{}.{} ({version})",
        props.runtime_name,
        props.runtime_version.major(),
        props.runtime_version.minor(),
        props.runtime_version.patch()
    );
    let system = instance
        .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
        .context("OpenXR: no headset found (is it connected and awake?)")?;
    if let Ok(sp) = instance.system_properties(system) {
        log::info!(
            "VR: headset {} (vendor {:#x}), up to {}x{} per eye",
            sp.system_name,
            sp.vendor_id,
            sp.graphics_properties.max_swapchain_image_width,
            sp.graphics_properties.max_swapchain_image_height
        );
    }
    if let Ok(views) = instance.enumerate_view_configuration_views(system, xr::ViewConfigurationType::PRIMARY_STEREO) {
        if let Some(v) = views.first() {
            let _ = EYE_SIZE.set((v.recommended_image_rect_width, v.recommended_image_rect_height));
        }
        for (i, v) in views.iter().enumerate() {
            log::info!(
                "VR: eye {i}: recommended {}x{}, {} samples",
                v.recommended_image_rect_width,
                v.recommended_image_rect_height,
                v.recommended_swapchain_sample_count
            );
        }
    }

    let reqs = instance.graphics_requirements::<xr::Vulkan>(system).context("OpenXR: Vulkan requirements")?;
    let target = xr::Version::new(VK_TARGET.0 as u16, VK_TARGET.1 as u16, 0);
    if target < reqs.min_api_version_supported {
        bail!(
            "the OpenXR runtime needs Vulkan {}.{} or newer",
            reqs.min_api_version_supported.major(),
            reqs.min_api_version_supported.minor()
        );
    }
    // The runtime's maximum is the newest version it was tested with, not a limit (SteamVR 2.19 names 1.2):
    // 1.3 is kept, as wgpu needs it, and the difference logged.
    if target > reqs.max_api_version_supported {
        log::info!(
            "VR: the runtime names Vulkan {}.{} as its newest tested; asking for {}.{} (wgpu's)",
            reqs.max_api_version_supported.major(),
            reqs.max_api_version_supported.minor(),
            target.major(),
            target.minor()
        );
    }
    let vk_version = vk::make_api_version(0, target.major() as u32, target.minor() as u32, 0);

    // SAFETY: the Vulkan loader of the system, as wgpu-hal loads it.
    let vk_entry = unsafe { ash::Entry::load() }.context("Vulkan loader")?;
    // The loader's own version, which wgpu-hal hands its instance (`Instance::init`), beside the asked-for one.
    // SAFETY: a plain query.
    let loader_version =
        unsafe { vk_entry.try_enumerate_instance_version() }.ok().flatten().unwrap_or(vk::API_VERSION_1_0);
    let flags = wgpu::InstanceFlags::default().with_env();
    let inst_exts = hal::vulkan::Instance::desired_extensions(&vk_entry, loader_version, flags)
        .map_err(|e| anyhow!("Vulkan instance extensions: {e}"))?;
    let inst_ext_ptrs: Vec<*const c_char> = inst_exts.iter().map(|e| e.as_ptr()).collect();
    let app_name = c"Overbright";
    let app_info =
        vk::ApplicationInfo::default().application_name(app_name).engine_name(app_name).api_version(vk_version);
    let create_info =
        vk::InstanceCreateInfo::default().application_info(&app_info).enabled_extension_names(&inst_ext_ptrs);
    // SAFETY: the create info and the strings it points at outlive the call; the runtime adds what it needs.
    let raw_instance = unsafe {
        instance.create_vulkan_instance(
            system,
            std::mem::transmute::<vk::PFN_vkGetInstanceProcAddr, xr::sys::platform::VkGetInstanceProcAddr>(
                vk_entry.static_fn().get_instance_proc_addr,
            ),
            &create_info as *const _ as *const _,
        )
    }
    .context("OpenXR: making the Vulkan instance")?
    .map_err(|r| anyhow!("OpenXR: the Vulkan instance was refused ({:?})", vk::Result::from_raw(r)))?;
    let raw_instance = vk::Instance::from_raw(raw_instance as u64);
    // SAFETY: made just now from `vk_entry`.
    let ash_instance = unsafe { ash::Instance::load(vk_entry.static_fn(), raw_instance) };
    // SAFETY: the instance made above.
    let phd = unsafe { instance.vulkan_graphics_device(system, raw_instance.as_raw() as _) }
        .context("OpenXR: the headset's GPU")?;
    let phd = vk::PhysicalDevice::from_raw(phd as u64);

    // SAFETY: `raw_instance` was made from `vk_entry` with `inst_exts` at `vk_version` and wgpu's flags. It is
    // never destroyed (the drop callback): the runtime's session holds it until the process ends.
    let hal_instance = unsafe {
        hal::vulkan::Instance::from_raw(
            vk_entry.clone(),
            ash_instance.clone(),
            loader_version,
            0,
            None,
            inst_exts,
            flags,
            Default::default(),
            false,
            Some(Box::new(|| ())),
        )
    }
    .map_err(|e| anyhow!("wgpu: the Vulkan instance: {e}"))?;
    let exposed = hal_instance.expose_adapter(phd).context("wgpu: the headset's GPU is not usable")?;
    // SAFETY: wgpu takes the hal instance over; the adapter is from it.
    let wgpu_instance = unsafe { wgpu::Instance::from_hal::<Vulkan>(hal_instance) };
    let adapter = unsafe { wgpu_instance.create_adapter_from_hal(exposed) };
    let info = adapter.get_info();
    log::info!("VR: GPU {} ({:?}, driver {} {})", info.name, info.backend, info.driver, info.driver_info);

    // The same features the flat game asks for (no Ray Traced tier in VR).
    let features = Gpu::device_features(&adapter);
    let limits = indirect_validation_limits(adapter.limits(), flags);
    let memory_hints = crate::render::core::gpu::memory_hints();
    let (family_index, family_queues) =
        graphics_family(&ash_instance, phd).context("Vulkan: the GPU has no graphics queue")?;
    // The session gets a queue of its own (index 1 of the same family) where the family has two: the runtime
    // submits on its queue inside xrBeginFrame / xrEndFrame on the frame thread, while the game submits on wgpu's
    // queue from its threads, and one VkQueue must never be used from two threads at once (Vulkan's external
    // synchronization; sharing it lost the device as soon as the game drew). With one queue only: shared, and
    // the risk named in the log.
    let xr_queue_index = if family_queues >= 2 { 1 } else { 0 };
    if xr_queue_index == 0 {
        log::warn!("VR: the GPU's graphics family has one queue; the headset shares the game's (may lose the device)");
    }
    // SAFETY: the adapter is a Vulkan one (made above).
    let hal_adapter = unsafe { adapter.as_hal::<Vulkan>() }.context("wgpu: not a Vulkan adapter")?;
    let dev_exts = hal_adapter.required_device_extensions(features);
    let dev_ext_ptrs: Vec<*const c_char> = dev_exts.iter().map(|e: &&CStr| e.as_ptr()).collect();
    let mut phd_features = hal_adapter.physical_device_features(&dev_exts, features);
    let priorities = [1.0f32, 1.0];
    let queue_info = [vk::DeviceQueueCreateInfo::default()
        .queue_family_index(family_index)
        .queue_priorities(&priorities[..xr_queue_index as usize + 1])];
    let dev_info =
        vk::DeviceCreateInfo::default().queue_create_infos(&queue_info).enabled_extension_names(&dev_ext_ptrs);
    let dev_info = phd_features.add_to_device_create(dev_info);
    // SAFETY: the create info and what it points at outlive the call.
    let raw_device = unsafe {
        instance.create_vulkan_device(
            system,
            std::mem::transmute::<vk::PFN_vkGetInstanceProcAddr, xr::sys::platform::VkGetInstanceProcAddr>(
                vk_entry.static_fn().get_instance_proc_addr,
            ),
            phd.as_raw() as _,
            &dev_info as *const _ as *const _,
        )
    }
    .context("OpenXR: making the Vulkan device")?
    .map_err(|r| anyhow!("OpenXR: the Vulkan device was refused ({:?})", vk::Result::from_raw(r)))?;
    let raw_device = vk::Device::from_raw(raw_device as u64);
    // SAFETY: made just now on `phd` of `ash_instance`.
    let ash_device = unsafe { ash::Device::load(ash_instance.fp_v1_0(), raw_device) };
    // SAFETY: made from this adapter with `family_index`, `dev_exts` and the adapter's own physical-device
    // features for `features`. Never destroyed by wgpu (the drop callback): the session uses it until the end.
    let open = unsafe {
        hal_adapter.device_from_raw(
            ash_device,
            Some(Box::new(|| ())),
            &dev_exts,
            features,
            &limits,
            &memory_hints,
            family_index,
            0,
        )
    }
    .map_err(|e| anyhow!("wgpu: the Vulkan device: {e}"))?;
    drop(hal_adapter);
    // SAFETY: `open` was made from this adapter with exactly `features`.
    let (device, queue) = unsafe {
        adapter.create_device_from_hal::<Vulkan>(
            open,
            &wgpu::DeviceDescriptor {
                label: Some("nfsu2 (VR)"),
                required_features: features,
                required_limits: limits,
                memory_hints,
                ..Default::default()
            },
        )
    }
    .context("wgpu: the VR device")?;

    // Debug aid: NFSU2_XR_NO_SESSION=1 keeps the device made through OpenXR but makes no session (no frames), to
    // tell a device problem from a session one.
    if std::env::var_os("NFSU2_XR_NO_SESSION").is_some_and(|v| v != "0") {
        log::warn!("VR: NFSU2_XR_NO_SESSION: device made through OpenXR, no session");
        return Ok((wgpu_instance.clone(), Gpu::assemble(wgpu_instance, adapter, device, queue)));
    }
    // SAFETY: the handles are the ones the runtime made above, alive for the process.
    let (session, waiter, stream) = unsafe {
        instance.create_session::<xr::Vulkan>(
            system,
            &xr::vulkan::SessionCreateInfo {
                instance: raw_instance.as_raw() as _,
                physical_device: phd.as_raw() as _,
                device: raw_device.as_raw() as _,
                queue_family_index: family_index,
                queue_index: xr_queue_index,
            },
        )
    }
    .context("OpenXR: the session")?;
    let space = session
        .create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)
        .context("OpenXR: the reference space")?;
    log::info!(
        "VR: session made (Vulkan {}.{}, queue family {family_index}, the game's queue 0, the headset's {xr_queue_index}); waiting for the headset",
        target.major(),
        target.minor()
    );
    let _ = SESSION.set(session.clone());
    // The controllers as a pad (NFSU2_VR_CONTROLLERS=0: not read at all).
    let controllers = if std::env::var("NFSU2_VR_CONTROLLERS").is_ok_and(|v| v.trim() == "0") {
        None
    } else {
        Controllers::new(&instance, &session)
            .inspect_err(|e| log::warn!("VR: the controllers are not read ({e:#})"))
            .ok()
    };
    let thread = {
        let (instance, session) = (instance.clone(), session.clone());
        std::thread::Builder::new()
            .name("xr frames".into())
            .spawn(move || frame_loop(instance, session, waiter, stream, space, controllers))
            .context("the VR frame thread")?
    };
    let _ = RUNNING.set(Running { _session: session, _thread: thread });
    Ok((wgpu_instance.clone(), Gpu::assemble(wgpu_instance, adapter, device, queue)))
}

/// wgpu-core's own clamp (`Instance::adjust_limits_for_indirect_validation`, wgpu-core 30.0.1), which it applies
/// only to the adapters it enumerates itself, not to one made with `create_adapter_from_hal`: with indirect-call
/// validation on (wgpu's default flags), the buffer limits must fit in a u32, or the device's creation panics
/// (`indirect_validation/draw.rs`: `limits.max_buffer_size <= u32::MAX`). The flat game's adapter gets the same.
fn indirect_validation_limits(mut limits: wgpu::Limits, flags: wgpu::InstanceFlags) -> wgpu::Limits {
    if flags.contains(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL) {
        limits.max_buffer_size = limits.max_buffer_size.min(u32::MAX as u64);
        limits.max_uniform_buffer_binding_size = limits.max_uniform_buffer_binding_size.min(u32::MAX as u64);
        limits.max_storage_buffer_binding_size =
            limits.max_storage_buffer_binding_size.min(u32::MAX as u64 & !(STORAGE_BINDING_SIZE_ALIGNMENT - 1));
    }
    limits
}

/// wgpu-types 30's `STORAGE_BINDING_SIZE_ALIGNMENT` (not re-exported by wgpu).
const STORAGE_BINDING_SIZE_ALIGNMENT: u64 = 4;

/// The first queue family that draws, and how many queues it has.
fn graphics_family(instance: &ash::Instance, phd: vk::PhysicalDevice) -> Option<(u32, u32)> {
    // SAFETY: `phd` is of `instance`.
    let families = unsafe { instance.get_physical_device_queue_family_properties(phd) };
    let i = families.iter().position(|f| f.queue_flags.contains(vk::QueueFlags::GRAPHICS))?;
    Some((i as u32, families[i].queue_count))
}

/// The headset's screen in cinema mode (VR phase 2): how far ahead of the start pose it hangs and how wide it is,
/// in metres; `NFSU2_VR_SCREEN=<distance>,<width>` overrides them (a check aid until a menu setting exists).
const SCREEN_DISTANCE_M: f32 = 2.5;
const SCREEN_WIDTH_M: f32 = 3.0;

fn screen_placement() -> (f32, f32) {
    std::env::var("NFSU2_VR_SCREEN")
        .ok()
        .and_then(|v| {
            let (d, w) = v.split_once(',')?;
            Some((d.trim().parse::<f32>().ok()?, w.trim().parse::<f32>().ok()?))
        })
        .filter(|&(d, w)| d > 0.1 && w > 0.1)
        .unwrap_or((SCREEN_DISTANCE_M, SCREEN_WIDTH_M))
}

/// The latest finished frame for the headset's screen: written by the game's frame ([`copy_frame`]), read by the
/// frame thread once per headset frame. The texture is the game's own, so the game never waits on the headset.
struct Screen {
    device: wgpu::Device,
    queue: wgpu::Queue,
    texture: wgpu::Texture,
}

static SCREEN: std::sync::Mutex<Option<Screen>> = std::sync::Mutex::new(None);

/// VR cinema: the command buffer copying the game's finished frame `src` (the window's image, which then needs
/// COPY_SRC) into the headset's screen texture, to be submitted with the frame; None without a headset session.
pub fn copy_frame(device: &wgpu::Device, queue: &wgpu::Queue, src: &wgpu::Texture) -> Option<wgpu::CommandBuffer> {
    if !active() || !src.usage().contains(wgpu::TextureUsages::COPY_SRC) {
        return None;
    }
    let size = src.size();
    let mut screen = SCREEN.lock().ok()?;
    if screen.as_ref().is_none_or(|s| s.texture.size() != size || s.texture.format() != src.format()) {
        log::info!("VR: screen {}x{} {:?}", size.width, size.height, src.format());
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vr screen"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: src.format(),
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        *screen = Some(Screen { device: device.clone(), queue: queue.clone(), texture });
    }
    let s = screen.as_ref()?;
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vr screen copy") });
    encoder.copy_texture_to_texture(src.as_image_copy(), s.texture.as_image_copy(), size);
    Some(encoder.finish())
}

/// The recommended size of one eye's image (the runtime's), before `NFSU2_VR_SCALE`.
static EYE_SIZE: OnceLock<(u32, u32)> = OnceLock::new();

/// An eye pair older than this is not shown (the game left the drive): the screen again.
const EYES_STALE: std::time::Duration = std::time::Duration::from_millis(300);

/// The head's two views at the next predicted display time, numbered (the frame thread's `locate_views`).
struct HeadViews {
    seq: u64,
    views: [xr::View; 2],
}

static HEAD: std::sync::Mutex<Option<HeadViews>> = std::sync::Mutex::new(None);
/// Signalled with each new `HEAD` (`wait_new_head`).
static HEAD_NEW: std::sync::Condvar = std::sync::Condvar::new();
/// The newest head sequence number the game's frames have started on.
static HEAD_TAKEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// While the headset runs: waits (at most two of its frames) for a head pose newer than the last frame's,
/// so each game frame starts as the headset begins one and each headset frame gets a new eye pair. A
/// timer at the headset's rate drifts against its clock: ~6 % of its frames showed the last pair again.
pub fn wait_new_head() {
    let Some(period) = frame_period() else { return };
    let seen = HEAD_TAKEN.load(Ordering::Relaxed);
    let Ok(head) = HEAD.lock() else { return };
    let seq_of = |h: &Option<HeadViews>| h.as_ref().map_or(0, |h| h.seq);
    if let Ok((head, _)) = HEAD_NEW.wait_timeout_while(head, period * 2, |h| seq_of(h) <= seen) {
        HEAD_TAKEN.store(seq_of(&head).max(seen), Ordering::Relaxed);
    }
}

/// The eyes' images the game draws into (three pairs, used in turn) and copies into the eyes' swapchains once
/// drawn (`publish_eyes`), with the views they were drawn for, so an image and its pose always match.
struct Eyes {
    size: (u32, u32),
    format: wgpu::TextureFormat,
    slots: [[wgpu::Texture; 2]; 3],
    depth: wgpu::Texture,
    latest: Option<(usize, [xr::View; 2], std::time::Instant)>,
    in_use: Option<usize>,
    drawn_seq: u64,
}

static EYES: std::sync::Mutex<Option<Eyes>> = std::sync::Mutex::new(None);

/// One eye's pose in the head's space (OpenXR's: x right, y up, -z ahead; metres) and its field of view (half
/// angles, radians; left and down negative).
#[derive(Clone, Copy, Debug)]
pub struct EyePose {
    pub position: glam::Vec3,
    pub orientation: glam::Quat,
    pub angle_left: f32,
    pub angle_right: f32,
    pub angle_up: f32,
    pub angle_down: f32,
}

/// The seat: where the head was when last recentred (OpenXR's LOCAL space, metres) and which way it faced (a
/// yaw about up, radians; 0 looks down -z). The eyes are placed relative to it, so the head starts at the game
/// camera looking ahead whatever the headset's own origin; the HUD panel and the screen sit ahead of it.
#[derive(Clone, Copy, Debug)]
struct Seat {
    position: glam::Vec3,
    yaw: f32,
}

static SEAT: std::sync::Mutex<Option<Seat>> = std::sync::Mutex::new(None);

/// The head moved in the car (the seat's frame: x right, y up, -z ahead; metres), by the VR head offset keys.
static HEAD_OFFSET: std::sync::Mutex<glam::Vec3> = std::sync::Mutex::new(glam::Vec3::ZERO);

/// Moves the head in the car by `delta` (the seat's frame), at most half a metre from the camera's place each way.
pub fn move_head(delta: glam::Vec3) {
    if let Ok(mut o) = HEAD_OFFSET.lock() {
        *o = (*o + delta).clamp(glam::Vec3::splat(-0.5), glam::Vec3::splat(0.5));
    }
}

/// The head back at the camera's place.
pub fn reset_head() {
    if let Ok(mut o) = HEAD_OFFSET.lock() {
        *o = glam::Vec3::ZERO;
    }
}
static RECENTER: AtomicBool = AtomicBool::new(false);

/// Recentre (the VR recenter key, and each race's start): the head's place and heading now become the seat.
pub fn recenter() {
    RECENTER.store(true, Ordering::Relaxed);
}

impl Seat {
    fn of(views: &[xr::View; 2]) -> Seat {
        let p = |v: &xr::View| glam::Vec3::new(v.pose.position.x, v.pose.position.y, v.pose.position.z);
        let o = views[0].pose.orientation;
        let f = glam::Quat::from_xyzw(o.x, o.y, o.z, o.w).normalize() * glam::Vec3::NEG_Z;
        Seat { position: (p(&views[0]) + p(&views[1])) * 0.5, yaw: (-f.x).atan2(-f.z) }
    }

    fn turn(&self) -> glam::Quat {
        glam::Quat::from_rotation_y(self.yaw)
    }

    /// A pose in LOCAL space `offset` ahead of the seat (in its frame), facing the way it faces.
    fn ahead(&self, offset: glam::Vec3) -> xr::Posef {
        let (p, q) = (self.position + self.turn() * offset, self.turn());
        xr::Posef {
            orientation: xr::Quaternionf { x: q.x, y: q.y, z: q.z, w: q.w },
            position: xr::Vector3f { x: p.x, y: p.y, z: p.z },
        }
    }
}

/// The seat for this pair of views: recentred when asked (or when there is none yet).
fn seat_for(views: &[xr::View; 2]) -> Seat {
    let Ok(mut seat) = SEAT.lock() else { return Seat::of(views) };
    if RECENTER.swap(false, Ordering::Relaxed) || seat.is_none() {
        let s = Seat::of(views);
        log::info!("VR: recentred (head at {:.2?} m, heading {:.0} degrees)", s.position, s.yaw.to_degrees());
        *seat = Some(s);
    }
    seat.unwrap_or_else(|| Seat::of(views))
}

/// The seat for the layers that sit ahead of it (none until the first recentre: the LOCAL origin's own).
fn current_seat() -> Seat {
    SEAT.lock().ok().and_then(|s| *s).unwrap_or(Seat { position: glam::Vec3::ZERO, yaw: 0.0 })
}

impl EyePose {
    /// The view relative to the seat (its frame: x right, y up, -z ahead).
    fn seated(v: &xr::View, seat: &Seat) -> EyePose {
        let mut e = EyePose::of(v);
        let back = seat.turn().inverse();
        e.position = back * (e.position - seat.position) + HEAD_OFFSET.lock().map_or(glam::Vec3::ZERO, |o| *o);
        e.orientation = (back * e.orientation).normalize();
        e
    }

    fn of(v: &xr::View) -> EyePose {
        let (p, o) = (v.pose.position, v.pose.orientation);
        EyePose {
            position: glam::Vec3::new(p.x, p.y, p.z),
            orientation: glam::Quat::from_xyzw(o.x, o.y, o.z, o.w).normalize(),
            angle_left: v.fov.angle_left,
            angle_right: v.fov.angle_right,
            angle_up: v.fov.angle_up,
            angle_down: v.fov.angle_down,
        }
    }
}

/// A pair of eye images for the game to draw into ([`begin_eyes`]), handed back with [`publish_eyes`].
pub struct EyeSlot {
    index: usize,
    seq: u64,
    views: [xr::View; 2],
    pub poses: [EyePose; 2],
    pub color: [wgpu::TextureView; 2],
    pub depth: wgpu::TextureView,
    pub size: (u32, u32),
    textures: [wgpu::Texture; 2],
}

/// The size of one eye's image: the runtime's recommendation times `NFSU2_VR_SCALE` (0.25..2, default 1).
fn eye_size() -> Option<(u32, u32)> {
    let (w, h) = *EYE_SIZE.get()?;
    let scale = std::env::var("NFSU2_VR_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|s| (0.25..=2.0).contains(s))
        .unwrap_or(1.0);
    Some((((w as f32) * scale).round().max(16.0) as u32, ((h as f32) * scale).round().max(16.0) as u32))
}

/// Stereo: a pair of eye images (colour in `format`, which must be copyable to the eyes' swapchains, and a shared
/// depth) with the head's newest views, when the headset has views the game has not drawn yet and a pair is free;
/// None otherwise (also without a session). At most once per headset frame, whatever the game's frame rate.
pub fn begin_eyes(device: &wgpu::Device, format: wgpu::TextureFormat) -> Option<EyeSlot> {
    if !active() || chain_format(format).is_none() {
        return None;
    }
    let (seq, views) = {
        let h = HEAD.lock().ok()?;
        let h = h.as_ref()?;
        (h.seq, h.views)
    };
    let size = eye_size()?;
    let mut eyes = EYES.lock().ok()?;
    if eyes.as_ref().is_none_or(|e| e.size != size || e.format != format) {
        log::info!("VR: eye images {}x{} {format:?}", size.0, size.1);
        let colour = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
        };
        let pair = || [colour("vr eye left"), colour("vr eye right")];
        let depth = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vr eye depth"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: crate::render::DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        *eyes = Some(Eyes {
            size,
            format,
            slots: [pair(), pair(), pair()],
            depth,
            latest: None,
            in_use: None,
            drawn_seq: 0,
        });
    }
    let e = eyes.as_mut()?;
    if seq <= e.drawn_seq {
        return None;
    }
    // A race starting (no pair for a second or more): recentred, so the head starts in the seat.
    if e.latest.is_none_or(|l| l.2.elapsed() > std::time::Duration::from_secs(1)) {
        RECENTER.store(true, Ordering::Relaxed);
    }
    let busy = (e.latest.map(|l| l.0), e.in_use);
    let index = (0..3).find(|i| busy.0 != Some(*i) && busy.1 != Some(*i))?;
    e.drawn_seq = seq;
    let view = |t: &wgpu::Texture| t.create_view(&Default::default());
    Some(EyeSlot {
        index,
        seq,
        views,
        poses: {
            let seat = seat_for(&views);
            [EyePose::seated(&views[0], &seat), EyePose::seated(&views[1], &seat)]
        },
        color: [view(&e.slots[index][0]), view(&e.slots[index][1])],
        depth: view(&e.depth),
        size,
        textures: e.slots[index].clone(),
    })
}

/// `--vr-dump-frames <dir>`: eye pairs saved there as PNG (a check aid: flipped, mirrored or swapped eyes and
/// the aspect show in files, without the headset).
static DUMP_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();

/// `--vr-dump-frames <dir>` (made if missing).
pub fn set_dump_dir(dir: std::path::PathBuf) {
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("--vr-dump-frames: {}: {e}", dir.display());
        return;
    }
    log::info!("VR: eye pairs saved to {} (every 2 s, 8 pairs)", dir.display());
    let _ = DUMP_DIR.set(dir);
}

/// One pair in `--vr-dump-frames`'s folder every 2 s, 8 at most (the GPU read back: the game waits for it).
fn dump_eyes(gpu: &Gpu, slot: &EyeSlot) {
    static DUMPED: std::sync::Mutex<(u32, Option<std::time::Instant>)> = std::sync::Mutex::new((0, None));
    let Some(dir) = DUMP_DIR.get() else { return };
    let Ok(mut d) = DUMPED.lock() else { return };
    if d.0 >= 8 || d.1.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(2)) {
        return;
    }
    *d = (d.0 + 1, Some(std::time::Instant::now()));
    for (eye, texture) in ["left", "right"].iter().zip(&slot.textures) {
        let path = dir.join(format!("eye-{:02}-{eye}.png", d.0));
        let saved = crate::render::read_back_rgba8(gpu, texture).and_then(|rgba| {
            image::save_buffer(&path, &rgba, texture.width(), texture.height(), image::ColorType::Rgba8)
                .map_err(Into::into)
        });
        match saved {
            Ok(()) => log::info!("VR: saved {}", path.display()),
            Err(e) => log::warn!("VR: {}: {e:#}", path.display()),
        }
    }
    let p = &slot.poses;
    log::info!(
        "VR: pair {:02}: left eye at {:?}, right eye at {:?} (head space, m); fov left eye {:.3} {:.3} {:.3} {:.3}",
        d.0,
        p[0].position,
        p[1].position,
        p[0].angle_left,
        p[0].angle_right,
        p[0].angle_up,
        p[0].angle_down
    );
}

/// The eyes' swapchains, filled on the game's thread (`publish_eyes`), and the views of the pair last released
/// into them, which the frame thread submits with them. Locked only around acquiring, releasing and submitting.
struct EyeChains {
    chains: [ScreenChain; 2],
    shown: Option<([xr::View; 2], std::time::Instant)>,
}

static EYE_CHAINS: std::sync::Mutex<Option<EyeChains>> = std::sync::Mutex::new(None);
static EYES_FAILED: AtomicBool = AtomicBool::new(false);

/// The race's HUD in the headset: a see-through panel ahead (a quad layer over the eyes' projection), metres
/// ahead and wide; `NFSU2_VR_HUD=distance,width` overrides.
const HUD_DISTANCE_M: f32 = 1.8;
const HUD_WIDTH_M: f32 = 1.9;

fn hud_placement() -> (f32, f32) {
    std::env::var("NFSU2_VR_HUD")
        .ok()
        .and_then(|v| {
            let (d, w) = v.split_once(',')?;
            Some((d.trim().parse::<f32>().ok()?, w.trim().parse::<f32>().ok()?))
        })
        .filter(|&(d, w)| d > 0.1 && w > 0.1)
        .unwrap_or((HUD_DISTANCE_M, HUD_WIDTH_M))
}

/// The HUD's swapchain and when the game last released a picture into it (the frame thread shows it while fresh).
struct HudChain {
    chain: ScreenChain,
    shown: Option<std::time::Instant>,
}

static HUD: std::sync::Mutex<Option<HudChain>> = std::sync::Mutex::new(None);

/// The game's thread's pass that makes the HUD see-through: the HUD drawn over black and over white gives each
/// pixel's coverage (alpha = 1 − (white − black)) and its premultiplied colour (the one over black), whatever
/// blends drew it (the HUD's additive glows, its destination-alpha masks).
struct HudMerge {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    target: wgpu::Texture,
}

static HUD_MERGE: std::sync::Mutex<Option<HudMerge>> = std::sync::Mutex::new(None);

const HUD_MERGE_WGSL: &str = r#"
@group(0) @binding(0) var black: texture_2d<f32>;
@group(0) @binding(1) var white: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let c = vec2<i32>(pos.xy);
    let b = textureLoad(black, c, 0).rgb;
    let w = textureLoad(white, c, 0).rgb;
    let a = clamp(1.0 - dot(w - b, vec3<f32>(1.0 / 3.0)), 0.0, 1.0);
    return vec4<f32>(min(b, vec3<f32>(a)), a);
}
"#;

/// Whether the headset wants the race's HUD this frame: its session runs and it is showing the eyes.
pub fn hud_wanted() -> bool {
    frame_period().is_some()
        && !EYES_FAILED.load(Ordering::Relaxed)
        && EYE_CHAINS
            .lock()
            .ok()
            .is_some_and(|g| g.as_ref().and_then(|c| c.shown).is_some_and(|(_, at)| at.elapsed() <= EYES_STALE))
}

/// The HUD drawn over black and over white (the same size and format, sampled): made see-through and handed
/// to the headset, on the game's thread (finished on the GPU when this returns).
pub fn publish_hud(gpu: &Gpu, black: &wgpu::Texture, white: &wgpu::Texture) {
    if let Err(e) = hand_hud(gpu, black, white) {
        static WARNED: AtomicBool = AtomicBool::new(false);
        if !WARNED.swap(true, Ordering::Relaxed) {
            log::warn!("VR: HUD not shown: {e:#}");
        }
    }
}

fn hand_hud(gpu: &Gpu, black: &wgpu::Texture, white: &wgpu::Texture) -> Result<()> {
    if frame_period().is_none() {
        return Ok(());
    }
    let session = SESSION.get().context("no session")?;
    let device = &gpu.device;
    let mut merge = HUD_MERGE.lock().map_err(|_| anyhow!("poisoned"))?;
    if merge.as_ref().is_none_or(|m| m.target.size() != black.size() || m.target.format() != black.format()) {
        let format = black.format();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vr hud merge"),
            source: wgpu::ShaderSource::Wgsl(HUD_MERGE_WGSL.into()),
        });
        let entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vr hud merge"),
            entries: &[entry(0), entry(1)],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vr hud merge"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vr hud merge"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vr hud"),
            size: black.size(),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        log::info!("VR: HUD {}x{} {format:?}", target.width(), target.height());
        *merge = Some(HudMerge { pipeline, layout, target });
    }
    let m = merge.as_ref().context("the HUD's pass")?;
    let view = |t: &wgpu::Texture| t.create_view(&Default::default());
    let (bv, wv, tv) = (view(black), view(white), view(&m.target));
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("vr hud merge"),
        layout: &m.layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&bv) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&wv) },
        ],
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vr hud merge") });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vr hud merge"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &tv,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&m.pipeline);
        pass.set_bind_group(0, &bind, &[]);
        pass.draw(0..3, 0..1);
    }
    gpu.queue.submit([encoder.finish()]);
    // `--vr-dump-frames`: one HUD picture, a while into the race (premultiplied, see-through where it is clear).
    static HUD_DUMPS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if let Some(dir) = DUMP_DIR.get()
        && HUD_DUMPS.fetch_add(1, Ordering::Relaxed) == 600
    {
        let path = dir.join("hud.png");
        let t = &m.target;
        match crate::render::read_back_rgba8(gpu, t).and_then(|rgba| {
            image::save_buffer(&path, &rgba, t.width(), t.height(), image::ColorType::Rgba8).map_err(Into::into)
        }) {
            Ok(()) => log::info!("VR: saved {}", path.display()),
            Err(e) => log::warn!("VR: {}: {e:#}", path.display()),
        }
    }
    let lock = || HUD.lock().map_err(|_| anyhow!("the HUD's swapchain: poisoned"));
    let target = {
        let mut guard = lock()?;
        if guard.as_ref().is_some_and(|h| !h.chain.fits(&m.target)) {
            *guard = None;
        }
        if guard.is_none() {
            let chain = ScreenChain::new(session, device, m.target.size(), m.target.format())?;
            *guard = Some(HudChain { chain, shown: None });
        }
        guard.as_mut().context("the HUD's swapchain")?.chain.acquire()?
    };
    let copied = copy_into(device, &gpu.queue, &[(&m.target, &target)]);
    let mut guard = lock()?;
    let h = guard.as_mut().context("the HUD's swapchain went")?;
    let released = h.chain.release();
    copied?;
    released?;
    h.shown = Some(std::time::Instant::now());
    Ok(())
}

/// The cornering vignette (a comfort option, `NFSU2_VR_VIGNETTE=strength`, 0..1; off by default): the view's
/// edges darkened while the car turns hard, which takes the sense of rotation out of the side vision.
pub fn vignette_strength() -> f32 {
    static STRENGTH: OnceLock<f32> = OnceLock::new();
    *STRENGTH.get_or_init(|| {
        let s = std::env::var("NFSU2_VR_VIGNETTE")
            .ok()
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0);
        if s > 0.0 {
            log::info!("VR: cornering vignette at {s}");
        }
        s
    })
}

struct VignettePass {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
}

static VIGNETTE: std::sync::Mutex<Option<VignettePass>> = std::sync::Mutex::new(None);

const VIGNETTE_WGSL: &str = r#"
struct V {
    // The eye's field of view as tangents: left, right, up, down (left and down negative).
    tangents: vec4<f32>,
    // x: the darkening's amount 0..1, y: where it starts (a tangent from straight ahead).
    amount: vec4<f32>,
};
@group(0) @binding(0) var<uniform> v: V;

struct Out {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    var o: Out;
    o.position = vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
    o.uv = vec2<f32>(p.x, 1.0 - p.y);
    return o;
}

@fragment
fn fs(o: Out) -> @location(0) vec4<f32> {
    let t = vec2<f32>(mix(v.tangents.x, v.tangents.y, o.uv.x), mix(v.tangents.z, v.tangents.w, o.uv.y));
    let start = v.amount.y;
    let a = smoothstep(start, start + 0.45, length(t)) * v.amount.x;
    return vec4<f32>(0.0, 0.0, 0.0, a);
}
"#;

/// The cornering vignette over an eye's image (`amount` 0..1: how hard the car turns times the strength).
pub fn draw_vignette(
    gpu: &Gpu,
    encoder: &mut wgpu::CommandEncoder,
    target: &wgpu::TextureView,
    format: wgpu::TextureFormat,
    pose: &EyePose,
    amount: f32,
) {
    if amount <= 0.001 {
        return;
    }
    let device = &gpu.device;
    let Ok(mut pass) = VIGNETTE.lock() else { return };
    if pass.as_ref().is_none_or(|p| p.format != format) {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vr vignette"),
            source: wgpu::ShaderSource::Wgsl(VIGNETTE_WGSL.into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vr vignette"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vr vignette"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("vr vignette"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::COLOR,
                })],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        *pass = Some(VignettePass { pipeline, layout, format });
    }
    let Some(p) = pass.as_ref() else { return };
    let amount = amount.clamp(0.0, 1.0);
    // From a wide ring (about 60 degrees off centre) at a light turn to a tighter one (about 35) at the hardest.
    let start = 1.7 - 1.0 * amount;
    let values: [f32; 8] = [
        pose.angle_left.tan(),
        pose.angle_right.tan(),
        pose.angle_up.tan(),
        pose.angle_down.tan(),
        amount.min(0.85),
        start,
        0.0,
        0.0,
    ];
    let buffer = wgpu::util::DeviceExt::create_buffer_init(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("vr vignette"),
            contents: bytemuck::cast_slice(&values),
            usage: wgpu::BufferUsages::UNIFORM,
        },
    );
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("vr vignette"),
        layout: &p.layout,
        entries: &[wgpu::BindGroupEntry { binding: 0, resource: buffer.as_entire_binding() }],
    });
    let mut rp = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("vr vignette"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
        })],
        ..Default::default()
    });
    rp.set_pipeline(&p.pipeline);
    rp.set_bind_group(0, &bind, &[]);
    rp.draw(0..3, 0..1);
}

/// How hard the view turns, 0..1, from the game camera's heading: its turn rate (radians a second) eased in
/// over 0.6..2.0 rad/s and smoothed over about a fifth of a second (no flicker at the edges of a turn).
pub fn turn_amount(forward: glam::Vec3) -> f32 {
    static LAST: std::sync::Mutex<Option<(f32, std::time::Instant, f32)>> = std::sync::Mutex::new(None);
    let yaw = forward.y.atan2(forward.x);
    let now = std::time::Instant::now();
    let Ok(mut last) = LAST.lock() else { return 0.0 };
    let amount = match *last {
        Some((y, t, smoothed)) => {
            let dt = (now - t).as_secs_f32().max(1e-3);
            let mut d = yaw - y;
            if d > std::f32::consts::PI {
                d -= std::f32::consts::TAU;
            } else if d < -std::f32::consts::PI {
                d += std::f32::consts::TAU;
            }
            let target = ((d.abs() / dt - 0.6) / 1.4).clamp(0.0, 1.0);
            let k = (dt / 0.2).min(1.0);
            smoothed + (target - smoothed) * k
        }
        None => 0.0,
    };
    *last = Some((yaw, now, amount));
    amount
}

/// The headset's controllers, read as a standard pad: the left stick steers, the right trigger is the throttle
/// and the left one the brake, A B X Y the face buttons, the grips the bumpers, the left menu button Start and
/// the sticks' clicks L3 / R3 (the game's Modern layout and the Controls page take it from there).
struct Controllers {
    set: xr::ActionSet,
    sticks: [xr::Action<xr::Vector2f>; 2],
    triggers: [xr::Action<f32>; 2],
    grips: [xr::Action<f32>; 2],
    /// (index in `PadInputs::buttons`, `ob_sim::pad::host::Btn`'s order; the action).
    buttons: Vec<(usize, xr::Action<bool>)>,
}

/// The controllers' last state while they are active (`pad_inputs`).
static PAD: std::sync::Mutex<Option<ob_settings::pad::extras::PadInputs>> = std::sync::Mutex::new(None);

/// The headset's controllers as a pad's inputs while the session has them (focused, a controller active);
/// None otherwise (the game then detaches the pad).
pub fn pad_inputs() -> Option<ob_settings::pad::extras::PadInputs> {
    PAD.lock().ok().and_then(|p| *p)
}

impl Controllers {
    fn new(instance: &xr::Instance, session: &xr::Session<xr::Vulkan>) -> Result<Controllers> {
        let set = instance.create_action_set("driving", "Driving", 0).context("OpenXR: the action set")?;
        let vec2 = |name: &str, label: &str| set.create_action::<xr::Vector2f>(name, label, &[]);
        let float = |name: &str, label: &str| set.create_action::<f32>(name, label, &[]);
        let button = |name: &str, label: &str| set.create_action::<bool>(name, label, &[]);
        let sticks = [vec2("left_stick", "Steer (left stick)")?, vec2("right_stick", "Right stick")?];
        let triggers =
            [float("left_trigger", "Brake (left trigger)")?, float("right_trigger", "Throttle (right trigger)")?];
        let grips = [float("left_grip", "Left grip")?, float("right_grip", "Right grip")?];
        // `Btn` order: South 0, East 1, West 2, North 3, L1 4, R1 5, L2 6, R2 7, Select 8, Start 9, Mode 10,
        // L3 11, R3 12.
        let named = [
            (0, "button_a", "A", "/user/hand/right/input/a/click"),
            (1, "button_b", "B", "/user/hand/right/input/b/click"),
            (2, "button_x", "X", "/user/hand/left/input/x/click"),
            (3, "button_y", "Y", "/user/hand/left/input/y/click"),
            (9, "button_menu", "Menu", "/user/hand/left/input/menu/click"),
            (11, "left_stick_click", "Left stick click", "/user/hand/left/input/thumbstick/click"),
            (12, "right_stick_click", "Right stick click", "/user/hand/right/input/thumbstick/click"),
        ];
        let mut buttons = Vec::new();
        for (index, name, label, _) in named {
            buttons.push((index, button(name, label)?));
        }
        let path = |p: &str| instance.string_to_path(p).with_context(|| format!("OpenXR: path {p}"));
        let mut bindings = vec![
            xr::Binding::new(&sticks[0], path("/user/hand/left/input/thumbstick")?),
            xr::Binding::new(&sticks[1], path("/user/hand/right/input/thumbstick")?),
            xr::Binding::new(&triggers[0], path("/user/hand/left/input/trigger/value")?),
            xr::Binding::new(&triggers[1], path("/user/hand/right/input/trigger/value")?),
            xr::Binding::new(&grips[0], path("/user/hand/left/input/squeeze/value")?),
            xr::Binding::new(&grips[1], path("/user/hand/right/input/squeeze/value")?),
        ];
        for ((_, action), (_, _, _, p)) in buttons.iter().zip(named) {
            bindings.push(xr::Binding::new(action, path(p)?));
        }
        instance
            .suggest_interaction_profile_bindings(path("/interaction_profiles/oculus/touch_controller")?, &bindings)
            .context("OpenXR: the Touch controllers' bindings")?;
        session.attach_action_sets(&[&set]).context("OpenXR: attaching the action set")?;
        log::info!(
            "VR: the controllers drive as a pad (left stick steers, right trigger throttle, left trigger brake)"
        );
        Ok(Controllers { set, sticks, triggers, grips, buttons })
    }

    /// The state now, when a controller is active (the session focused and a controller on).
    fn read(&self, session: &xr::Session<xr::Vulkan>) -> Option<ob_settings::pad::extras::PadInputs> {
        session.sync_actions(&[xr::ActiveActionSet::new(&self.set)]).ok()?;
        let null = xr::Path::NULL;
        let mut active = false;
        let mut stick = |a: &xr::Action<xr::Vector2f>| {
            a.state(session, null).ok().filter(|s| s.is_active).map_or([0.0, 0.0], |s| {
                active = true;
                [s.current_state.x, s.current_state.y]
            })
        };
        let (l, r) = (stick(&self.sticks[0]), stick(&self.sticks[1]));
        let mut float = |a: &xr::Action<f32>| {
            a.state(session, null).ok().filter(|s| s.is_active).map_or(0.0, |s| {
                active = true;
                s.current_state.clamp(0.0, 1.0)
            })
        };
        let triggers = [float(&self.triggers[0]), float(&self.triggers[1])];
        let grips = [float(&self.grips[0]), float(&self.grips[1])];
        let mut buttons = [false; 17];
        for (index, a) in &self.buttons {
            buttons[*index] = a.state(session, null).ok().is_some_and(|s| s.is_active && s.current_state);
        }
        buttons[4] = grips[0] > 0.5;
        buttons[5] = grips[1] > 0.5;
        active.then_some(ob_settings::pad::extras::PadInputs {
            sticks: [l[0], l[1], r[0], r[1]],
            triggers,
            z: [0.0; 2],
            buttons,
        })
    }
}

/// The session over: its eye swapchains go with it (after the GPU is idle, `ScreenChain`'s drop).
fn drop_eye_chains() {
    if let Ok(mut p) = PAD.lock() {
        *p = None;
    }
    if let Ok(mut g) = EYE_CHAINS.lock() {
        *g = None;
    }
    if let Ok(mut g) = HUD.lock() {
        *g = None;
    }
}

/// The pair drawn (both eyes' work finished on the GPU): copied into the eyes' swapchains here, on the game's
/// thread, and named the newest for the headset.
pub fn publish_eyes(gpu: &Gpu, slot: EyeSlot) {
    dump_eyes(gpu, &slot);
    if let Ok(mut eyes) = EYES.lock()
        && let Some(e) = eyes.as_mut()
    {
        let _ = slot.seq;
        e.latest = Some((slot.index, slot.views, std::time::Instant::now()));
    }
    if let Err(e) = hand_eyes(gpu, &slot) {
        log::warn!("VR: eye pair not shown: {e:#}");
    }
}

fn hand_eyes(gpu: &Gpu, slot: &EyeSlot) -> Result<()> {
    // Not while the session is stopped (its swapchains wait for it) or after a failure.
    if frame_period().is_none() || EYES_FAILED.load(Ordering::Relaxed) {
        return Ok(());
    }
    let session = SESSION.get().context("no session")?;
    let lock = || EYE_CHAINS.lock().map_err(|_| anyhow!("the eyes' swapchains: poisoned"));
    let targets = {
        let mut guard = lock()?;
        if guard.as_ref().is_some_and(|c| !c.chains.iter().zip(&slot.textures).all(|(c, t)| c.fits(t))) {
            *guard = None;
        }
        if guard.is_none() {
            let make = |t: &wgpu::Texture| ScreenChain::new(session, &gpu.device, t.size(), t.format());
            match (make(&slot.textures[0]), make(&slot.textures[1])) {
                (Ok(l), Ok(r)) => *guard = Some(EyeChains { chains: [l, r], shown: None }),
                (Err(e), _) | (_, Err(e)) => {
                    EYES_FAILED.store(true, Ordering::Relaxed);
                    return Err(e.context("no eye swapchain; the screen instead"));
                }
            }
        }
        let c = guard.as_mut().context("the eyes' swapchains")?;
        let left = c.chains[0].acquire()?;
        let right = match c.chains[1].acquire() {
            Ok(r) => r,
            Err(e) => {
                let _ = c.chains[0].release();
                return Err(e);
            }
        };
        [left, right]
    };
    // The copy and its wait outside the lock: the frame thread may submit the last released pair meanwhile.
    let copied =
        copy_into(&gpu.device, &gpu.queue, &[(&slot.textures[0], &targets[0]), (&slot.textures[1], &targets[1])]);
    let mut guard = lock()?;
    let c = guard.as_mut().context("the eyes' swapchains went")?;
    let released = c.chains[0].release().and(c.chains[1].release());
    copied?;
    released?;
    c.shown = Some((slot.views, std::time::Instant::now()));
    Ok(())
}

/// An eye's camera: the game's camera `base` is the head's place at the start (the session's LOCAL space), the
/// eye's pose is laid on it in the camera's frame (OpenXR's x right, y up, -z ahead), metres being the game's
/// units. `steady_horizon` (the comfort default): the frame keeps the world's up, so the car's pitch and roll do
/// not tilt the player's horizon; otherwise the camera's full frame (its lean included).
pub fn eye_camera(
    base: &ob_core::draw::camera::Camera,
    pose: &EyePose,
    steady_horizon: bool,
) -> ob_core::draw::camera::Camera {
    use glam::Vec3;
    let f = base.forward();
    let (fwd, right, up) = if steady_horizon {
        let flat = Vec3::new(f.x, f.y, 0.0).normalize_or(Vec3::Y);
        (flat, flat.cross(Vec3::Z).normalize_or(Vec3::X), Vec3::Z)
    } else {
        let r = f.cross(base.up).normalize_or(f.cross(Vec3::Z).normalize_or(Vec3::X));
        (f, r, r.cross(f))
    };
    let to_world = |v: Vec3| right * v.x + up * v.y - fwd * v.z;
    let eye = ob_core::draw::camera::EyeView {
        forward: to_world(pose.orientation * Vec3::NEG_Z),
        up: to_world(pose.orientation * Vec3::Y),
        angle_left: pose.angle_left,
        angle_right: pose.angle_right,
        angle_up: pose.angle_up,
        angle_down: pose.angle_down,
    };
    base.with_eye(base.position + to_world(pose.position), eye)
}

/// The headset's swapchain for the screen, its images wrapped as wgpu textures.
struct ScreenChain {
    textures: Vec<wgpu::Texture>,
    handle: xr::Swapchain<xr::Vulkan>,
    device: wgpu::Device,
    size: wgpu::Extent3d,
    source_format: wgpu::TextureFormat,
}

impl Drop for ScreenChain {
    /// The textures first and the GPU idle before the swapchain goes (the field order drops `handle`
    /// after this): the runtime frees the images with it, and no copy may still be reading or writing them.
    fn drop(&mut self) {
        self.textures.clear();
        if let Err(e) = self
            .device
            .poll(wgpu::PollType::Wait { submission_index: None, timeout: Some(std::time::Duration::from_secs(1)) })
        {
            log::warn!("VR: waiting for the GPU before a swapchain goes: {e}");
        }
    }
}

/// The headset's frame period while its session runs (nanoseconds; 0 when it does not), which paces the game
/// (`frame_period`).
static PERIOD_NS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The headset's frame period while its session runs: the game draws no faster (each of its frames is
/// a GPU queue's worth of work the headset's copy waits behind; uncapped, the window ran at ~900 fps and
/// the headset missed frames).
pub fn frame_period() -> Option<std::time::Duration> {
    match PERIOD_NS.load(Ordering::Relaxed) {
        0 => None,
        ns => Some(std::time::Duration::from_nanos(ns)),
    }
}

/// The swapchain format for a screen of `format`: its sRGB twin, so the runtime reads the game's gamma-encoded
/// bytes as the display colours they are (the copy keeps the bytes; copies between the two are allowed), as a
/// Vulkan format and the wgpu one. None for formats the copy cannot take.
fn chain_format(format: wgpu::TextureFormat) -> Option<(vk::Format, wgpu::TextureFormat)> {
    use wgpu::TextureFormat as F;
    match format {
        F::Bgra8Unorm | F::Bgra8UnormSrgb => Some((vk::Format::B8G8R8A8_SRGB, F::Bgra8UnormSrgb)),
        F::Rgba8Unorm | F::Rgba8UnormSrgb => Some((vk::Format::R8G8B8A8_SRGB, F::Rgba8UnormSrgb)),
        _ => None,
    }
}

impl ScreenChain {
    fn new(
        session: &xr::Session<xr::Vulkan>,
        device: &wgpu::Device,
        size: wgpu::Extent3d,
        source_format: wgpu::TextureFormat,
    ) -> Result<ScreenChain> {
        let (vk_format, wgpu_format) = chain_format(source_format)
            .with_context(|| format!("no headset format for the frame's {source_format:?}"))?;
        let offered = session.enumerate_swapchain_formats().context("OpenXR: swapchain formats")?;
        if !offered.contains(&(vk_format.as_raw() as u32)) {
            bail!("the runtime offers no {vk_format:?} swapchain (offers {offered:?})");
        }
        let handle = session
            .create_swapchain(&xr::SwapchainCreateInfo {
                create_flags: xr::SwapchainCreateFlags::EMPTY,
                usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT | xr::SwapchainUsageFlags::TRANSFER_DST,
                format: vk_format.as_raw() as u32,
                sample_count: 1,
                width: size.width,
                height: size.height,
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .context("OpenXR: the screen's swapchain")?;
        let images = handle.enumerate_images().context("OpenXR: the swapchain's images")?;
        let wgpu_desc = wgpu::TextureDescriptor {
            label: Some("vr swapchain image"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        };
        let mut textures = Vec::with_capacity(images.len());
        for image in images {
            // SAFETY: the device is a Vulkan one (`open`).
            let hal_device = unsafe { device.as_hal::<Vulkan>() }.context("wgpu: not a Vulkan device")?;
            // SAFETY: the runtime made the image for this device with the size, format and usage above; it owns
            // it and its memory (the drop callback, External) and frees them with the swapchain, which outlives
            // these textures (dropped first, `ScreenChain`'s field order).
            let hal_texture = unsafe {
                hal_device.texture_from_raw(
                    vk::Image::from_raw(image),
                    &hal::TextureDescriptor {
                        label: Some("vr swapchain image"),
                        size,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                        format: wgpu_format,
                        usage: wgpu::TextureUses::COLOR_TARGET | wgpu::TextureUses::COPY_DST,
                        memory_flags: hal::MemoryFlags::empty(),
                        view_formats: Vec::new(),
                    },
                    Some(Box::new(|| ())),
                    hal::vulkan::TextureMemory::External,
                )
            };
            drop(hal_device);
            // SAFETY: made from this device as described; XR_KHR_vulkan_enable hands colour swapchain images over
            // in COLOR_ATTACHMENT_OPTIMAL and takes them back so (`present` ends each use with a colour pass).
            textures.push(unsafe {
                device.create_texture_from_hal::<Vulkan>(hal_texture, &wgpu_desc, wgpu::TextureUses::COLOR_TARGET)
            });
        }
        log::info!("VR: swapchain {}x{} {vk_format:?}, {} images", size.width, size.height, textures.len());
        Ok(ScreenChain { textures, handle, device: device.clone(), size, source_format })
    }

    fn fits(&self, texture: &wgpu::Texture) -> bool {
        self.size == texture.size() && self.source_format == texture.format()
    }

    /// The latest frame into the next swapchain image, finished on the GPU before the image goes back to the
    /// runtime: the runtime syncs with its own queue only (queue 1), and the copy runs on wgpu's (queue 0).
    fn present(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, source: &wgpu::Texture) -> Result<()> {
        let target = self.acquire()?;
        let result = copy_into(device, queue, &[(source, &target)]);
        // Released whatever happened (an acquired image must go back before the next acquire).
        self.release()?;
        result
    }

    /// The next image, acquired and waited for (hand it back with `release`).
    fn acquire(&mut self) -> Result<wgpu::Texture> {
        let index = self.handle.acquire_image().context("OpenXR: acquire")? as usize;
        if let Err(e) = self.handle.wait_image(xr::Duration::INFINITE) {
            let _ = self.handle.release_image();
            return Err(anyhow!("OpenXR: wait image: {e}"));
        }
        match self.textures.get(index) {
            Some(t) => Ok(t.clone()),
            None => {
                let _ = self.handle.release_image();
                bail!("OpenXR: image index {index} out of range")
            }
        }
    }

    fn release(&mut self) -> Result<()> {
        self.handle.release_image().context("OpenXR: release")
    }
}

/// Each source into its swapchain image, finished on the GPU when this returns (the runtime syncs with its own
/// queue only). An empty colour pass leaves each image in COLOR_ATTACHMENT_OPTIMAL, the layout the runtime takes
/// it in.
fn copy_into(device: &wgpu::Device, queue: &wgpu::Queue, pairs: &[(&wgpu::Texture, &wgpu::Texture)]) -> Result<()> {
    let mut encoder =
        device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("vr swapchain present") });
    for (source, target) in pairs {
        encoder.copy_texture_to_texture(source.as_image_copy(), target.as_image_copy(), target.size());
        let view = target.create_view(&Default::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("vr swapchain layout"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        }));
    }
    let submitted = queue.submit([encoder.finish()]);
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submitted),
            timeout: Some(std::time::Duration::from_secs(1)),
        })
        .map_err(|e| anyhow!("wgpu: waiting for the swapchain copy: {e}"))?;
    Ok(())
}

/// Where the headset's frames hitch: frames it skipped (the display time
/// jumping by more than a period), frames that showed the same eye pair
/// again (the game late), and the eye copy's time. Logged every 600
/// frames when anything happened, and at once for a long gap.
#[derive(Default)]
struct Pacing {
    last_display: Option<i64>,
    /// This thread's last frame: from wait_frame's return to end_frame's, and the part spent waiting for the
    /// eyes' swapchains' lock (a late frame here is this thread's doing; a prompt one, the runtime's).
    work: std::time::Duration,
    lock_wait: std::time::Duration,
    prev: (std::time::Duration, std::time::Duration),
    last_pair: Option<std::time::Instant>,
    repeat_run: u32,
    missed: u32,
    repeats: u32,
    longest_repeat: u32,
    logged: u32,
}

impl Pacing {
    fn pair(&mut self, at: std::time::Instant) {
        if self.last_pair == Some(at) {
            self.repeats += 1;
            self.repeat_run += 1;
            self.longest_repeat = self.longest_repeat.max(self.repeat_run);
        } else {
            if self.repeat_run >= 3 && self.logged < 40 {
                self.logged += 1;
                log::info!("VR pacing: the game's eye pair held for {} headset frames", self.repeat_run + 1);
            }
            self.repeat_run = 0;
            self.last_pair = Some(at);
        }
    }

    fn frame(&mut self, display: xr::Time, period: xr::Duration, frames: u64) {
        let (t, p) = (display.as_nanos(), period.as_nanos().max(1));
        if let Some(last) = self.last_display {
            let skipped = ((t - last) as f64 / p as f64).round() as i64 - 1;
            if skipped > 0 {
                self.missed += skipped as u32;
                if self.logged < 60 {
                    self.logged += 1;
                    log::info!(
                        "VR pacing: the headset skipped {skipped} frame(s); this thread's frame before took {:.1} ms ({:.1} ms of it waiting for the eyes' lock), the period {:.1} ms",
                        self.prev.0.as_secs_f64() * 1e3,
                        self.prev.1.as_secs_f64() * 1e3,
                        p as f64 / 1e6
                    );
                }
            }
        }
        self.last_display = Some(t);
        self.prev = (self.work, self.lock_wait);
        if frames % 600 == 0 {
            if self.missed > 0 || self.repeats > 0 {
                log::info!(
                    "VR pacing: last 600 frames: {} skipped by the headset, {} repeated eye pairs (longest run {})",
                    self.missed,
                    self.repeats,
                    self.longest_repeat + 1
                );
            }
            (self.missed, self.repeats, self.longest_repeat) = (0, 0, 0);
        }
    }
}

/// The session's events and frames: begun when the runtime says ready, ended when it stops; while it runs, each
/// frame shows the game's latest frame on a screen ahead (a quad layer, so the runtime warps it sharp for the
/// lenses), or nothing before the game's first frame. The thread ends with the session.
/// In a race, the game's newest eye pair (a projection layer) instead, which the game's thread put in the
/// eyes' swapchains (`publish_eyes`): this thread does no GPU work for it, so the game's queue cannot make it late.
fn frame_loop(
    instance: xr::Instance,
    session: xr::Session<xr::Vulkan>,
    mut waiter: xr::FrameWaiter,
    mut stream: xr::FrameStream<xr::Vulkan>,
    space: xr::Space,
    controllers: Option<Controllers>,
) {
    let mut events = xr::EventDataBuffer::new();
    let mut running = false;
    let mut frames: u64 = 0;
    let mut chain: Option<ScreenChain> = None;
    let mut chain_failed = false;
    let mut stereo_logged = false;
    let mut pace = Pacing::default();
    let mut pad_seen: Option<std::time::Instant> = None;
    let (distance, width) = screen_placement();
    log::info!("VR: screen {width} m wide, {distance} m ahead");
    let (hud_distance, hud_width) = hud_placement();
    log::info!("VR: race HUD {hud_width} m wide, {hud_distance} m ahead");
    loop {
        while let Some(event) = match instance.poll_event(&mut events) {
            Ok(e) => e,
            Err(e) => {
                log::warn!("VR: events: {e}; the flat game goes on");
                PERIOD_NS.store(0, Ordering::Relaxed);
                drop_eye_chains();
                return;
            }
        } {
            match event {
                xr::Event::SessionStateChanged(s) => {
                    let state = s.state();
                    log::info!("VR: session {state:?}");
                    match state {
                        xr::SessionState::READY => match session.begin(xr::ViewConfigurationType::PRIMARY_STEREO) {
                            Ok(_) => running = true,
                            Err(e) => log::warn!("VR: begin: {e}"),
                        },
                        xr::SessionState::STOPPING => {
                            running = false;
                            PERIOD_NS.store(0, Ordering::Relaxed);
                            if let Err(e) = session.end() {
                                log::warn!("VR: end: {e}");
                            }
                        }
                        xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => {
                            PERIOD_NS.store(0, Ordering::Relaxed);
                            drop_eye_chains();
                            log::info!("VR: session over after {frames} frames; the flat game goes on");
                            return;
                        }
                        _ => {}
                    }
                }
                xr::Event::InstanceLossPending(_) => {
                    PERIOD_NS.store(0, Ordering::Relaxed);
                    drop_eye_chains();
                    log::warn!("VR: the runtime is going away; the flat game goes on");
                    return;
                }
                xr::Event::EventsLost(e) => log::warn!("VR: {} events lost", e.lost_event_count()),
                _ => {}
            }
        }
        if !running {
            std::thread::sleep(std::time::Duration::from_millis(50));
            continue;
        }
        // Paced by the runtime (wait_frame blocks until the next display time), on this thread only.
        let state = match waiter.wait() {
            Ok(s) => s,
            Err(e) => {
                log::warn!("VR: wait_frame: {e}");
                // Not a busy loop (and a log flood) while the runtime keeps refusing.
                std::thread::sleep(std::time::Duration::from_millis(50));
                continue;
            }
        };
        let woke = std::time::Instant::now();
        // The controllers' state for the game's next pad poll (`pad_inputs`).
        if let Some(c) = &controllers {
            // A controller lost for a moment (picked up, out of the cameras' view) leaves the pad attached with
            // nothing pressed for up to three seconds, so the game does not see it unplugged and back.
            let read = match c.read(&session) {
                Some(p) => {
                    pad_seen = Some(woke);
                    Some(p)
                }
                None if pad_seen.is_some_and(|t| woke - t < std::time::Duration::from_secs(3)) => {
                    Some(Default::default())
                }
                None => None,
            };
            if let Ok(mut p) = PAD.lock() {
                *p = read;
            }
        }
        // The head's eyes at the predicted display time, for the game's next stereo frame (`begin_eyes`).
        match session.locate_views(xr::ViewConfigurationType::PRIMARY_STEREO, state.predicted_display_time, &space) {
            Ok((flags, views))
                if views.len() == 2
                    && flags.contains(xr::ViewStateFlags::ORIENTATION_VALID | xr::ViewStateFlags::POSITION_VALID) =>
            {
                if let Ok(mut h) = HEAD.lock() {
                    let seq = h.as_ref().map_or(1, |h| h.seq + 1);
                    *h = Some(HeadViews { seq, views: [views[0], views[1]] });
                }
                HEAD_NEW.notify_all();
                // The first views, and a recentre asked outside a race (the screen's): the seat from them.
                if RECENTER.load(Ordering::Relaxed) || SEAT.lock().is_ok_and(|s| s.is_none()) {
                    seat_for(&[views[0], views[1]]);
                }
            }
            Ok(_) => {}
            Err(e) => log::warn!("VR: locate_views: {e}"),
        }
        if let Err(e) = stream.begin() {
            log::warn!("VR: begin_frame: {e}");
            continue;
        }
        // Stereo: the eye pair the game last released into the eyes' swapchains, with the views it was drawn for.
        let lock_at = std::time::Instant::now();
        let eye_guard = if state.should_render { EYE_CHAINS.lock().ok() } else { None };
        pace.lock_wait = lock_at.elapsed();
        let stereo = eye_guard.as_ref().and_then(|g| g.as_ref()).and_then(|c| {
            let (views, at) = c.shown?;
            (at.elapsed() <= EYES_STALE).then_some((views, at, &c.chains[0], &c.chains[1]))
        });
        if let Some((_, at, _, _)) = stereo {
            pace.pair(at);
            if !stereo_logged {
                stereo_logged = true;
                log::info!("VR: stereo frames shown");
            }
        }
        // The game's latest frame into the swapchain (made, or made again for a new size, on demand).
        let mut shown = false;
        if stereo.is_none() && state.should_render && !chain_failed {
            let guard = SCREEN.lock().ok();
            if let Some(screen) = guard.as_ref().and_then(|g| g.as_ref()) {
                if chain.as_ref().is_some_and(|c| !c.fits(&screen.texture)) {
                    chain = None;
                }
                if chain.is_none() {
                    match ScreenChain::new(&session, &screen.device, screen.texture.size(), screen.texture.format()) {
                        Ok(c) => chain = Some(c),
                        Err(e) => {
                            log::warn!("VR: no screen ({e:#}); the headset stays empty");
                            chain_failed = true;
                        }
                    }
                }
                if let Some(c) = chain.as_mut() {
                    match c.present(&screen.device, &screen.queue, &screen.texture) {
                        Ok(()) => shown = true,
                        Err(e) => log::warn!("VR: screen frame skipped: {e:#}"),
                    }
                }
            }
        }
        let ended = if let Some((views, _, l, r)) = stereo {
            let rect = |c: &ScreenChain| xr::Rect2Di {
                offset: xr::Offset2Di { x: 0, y: 0 },
                extent: xr::Extent2Di { width: c.size.width as i32, height: c.size.height as i32 },
            };
            let projection_views = [
                xr::CompositionLayerProjectionView::new().pose(views[0].pose).fov(views[0].fov).sub_image(
                    xr::SwapchainSubImage::new().swapchain(&l.handle).image_array_index(0).image_rect(rect(l)),
                ),
                xr::CompositionLayerProjectionView::new().pose(views[1].pose).fov(views[1].fov).sub_image(
                    xr::SwapchainSubImage::new().swapchain(&r.handle).image_array_index(0).image_rect(rect(r)),
                ),
            ];
            let projection = xr::CompositionLayerProjection::new().space(&space).views(&projection_views);
            shown = true;
            // The race's HUD over it while the game keeps it fresh (`publish_hud`).
            let hud_guard = HUD.lock().ok();
            let hud = hud_guard
                .as_ref()
                .and_then(|g| g.as_ref())
                .filter(|h| h.shown.is_some_and(|at| at.elapsed() <= EYES_STALE))
                .map(|h| {
                    let c = &h.chain;
                    let (w, ht) = (c.size.width as f32, c.size.height as f32);
                    xr::CompositionLayerQuad::new()
                        .layer_flags(xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA)
                        .space(&space)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(
                            xr::SwapchainSubImage::new().swapchain(&c.handle).image_array_index(0).image_rect(rect(c)),
                        )
                        .pose(current_seat().ahead(glam::Vec3::new(0.0, -0.1, -hud_distance)))
                        .size(xr::Extent2Df { width: hud_width, height: hud_width * ht / w })
                });
            let mut layers: Vec<&xr::CompositionLayerBase<xr::Vulkan>> = vec![&projection];
            if let Some(q) = hud.as_ref() {
                layers.push(q);
            }
            stream.end(state.predicted_display_time, xr::EnvironmentBlendMode::OPAQUE, &layers)
        } else {
            match chain.as_ref().filter(|_| shown) {
                Some(c) => {
                    let (w, h) = (c.size.width as f32, c.size.height as f32);
                    let quad = xr::CompositionLayerQuad::new()
                        .space(&space)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(xr::SwapchainSubImage::new().swapchain(&c.handle).image_array_index(0).image_rect(
                            xr::Rect2Di {
                                offset: xr::Offset2Di { x: 0, y: 0 },
                                extent: xr::Extent2Di { width: c.size.width as i32, height: c.size.height as i32 },
                            },
                        ))
                        .pose(current_seat().ahead(glam::Vec3::new(0.0, 0.0, -distance)))
                        .size(xr::Extent2Df { width, height: width * h / w });
                    stream.end(state.predicted_display_time, xr::EnvironmentBlendMode::OPAQUE, &[&quad])
                }
                None => stream.end(state.predicted_display_time, xr::EnvironmentBlendMode::OPAQUE, &[]),
            }
        };
        let stereo = stereo.is_some();
        drop(eye_guard);
        if let Err(e) = ended {
            log::warn!("VR: end_frame: {e}");
            continue;
        }
        frames += 1;
        PERIOD_NS.store(state.predicted_display_period.as_nanos().max(0) as u64, Ordering::Relaxed);
        pace.work = woke.elapsed();
        pace.frame(state.predicted_display_time, state.predicted_display_period, frames);
        if frames == 1 || frames % 3600 == 0 {
            log::info!(
                "VR: {frames} frames submitted (every {:.2} ms), screen {}",
                state.predicted_display_period.as_nanos() as f64 / 1e6,
                if stereo {
                    "stereo"
                } else if shown {
                    "screen"
                } else {
                    "empty"
                }
            );
        }
    }
}
