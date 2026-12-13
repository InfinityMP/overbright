//! A guard around the Vulkan commands with which a Mesa driver records its
//! own internal ("meta") work, on Linux (docs/developing/mesa-meta-guard.md).
//!
//! Mesa's shared Vulkan runtime keeps the pipelines and layouts of a
//! driver's internal copies, clears, resolves and decompressions in one hash
//! table per device (`vk_meta`, src/vulkan/runtime/vk_meta.c). Its lookup
//! finds the entry under the table's lock but reads the entry's value after
//! unlocking it; an insert on another thread that grows the table frees the
//! old entries in between, and the lookup returns whatever has been written
//! there since. On RADV the next use of that "layout" faults (a texture
//! upload on a loading thread, `vkCmdCopyBufferToImage`, while another
//! loading thread made the table's 33rd entry). Recording command buffers on
//! several threads at once is valid Vulkan; the race is the driver's. It
//! needs a fresh device (the table grows only while new internal variants
//! are made) and a thread preempted for the length of that window, so it
//! showed only on a heavily loaded machine.
//!
//! The guard: on a Vulkan device whose driver is Mesa's, the commands that
//! can reach that table go through one lock, so no lookup runs while another
//! thread inserts. The device is opened as wgpu opens it (the same
//! extensions, features and queue), with these entry points wrapped. Draws,
//! binds and dispatches (the bulk of a frame's recording) are not wrapped;
//! the wrapped commands are short, so the lock costs the threads that record
//! in parallel close to nothing. `NFSU2_VK_META_GUARD=0` opens the device
//! as before (for measurement). Not covered: the ray-tracing extension's
//! acceleration-structure builds (loaded by wgpu from the instance).
//!
//! The driver's own entry points are kept per device: each guarded device
//! uses one of a few hook sets, shared by the live devices whose driver
//! entry points are the same and freed when the last of them is destroyed
//! (`vkDestroyDevice` is wrapped for that). A driver unloaded with its last
//! Vulkan instance and loaded again at another address takes a free set
//! again, and two drivers in one process each have their own.

use ash::vk;
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

/// The one lock around every wrapped command, of every device.
static LOCK: Mutex<()> = Mutex::new(());

/// The wrapped commands run so far (a test reads it).
pub static GUARDED_CALLS: AtomicUsize = AtomicUsize::new(0);

/// The hook sets: how many different driver loads can be guarded at once.
const SETS: usize = 4;

fn hold() -> std::sync::MutexGuard<'static, ()> {
    GUARDED_CALLS.fetch_add(1, Ordering::Relaxed);
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One wrapped command: its name, the driver's entry point per hook set and
/// the hook of each set.
struct Command {
    name: &'static str,
    real: &'static [AtomicPtr<c_void>; SETS],
    hook: fn(usize) -> *const c_void,
}

macro_rules! guarded {
    ($($name:ident = $cname:literal ($($arg:ident: $ty:ty),*);)*) => {
        $(
            #[allow(non_snake_case)]
            mod $name {
                use super::*;
                /// The driver's own entry point, per hook set (written while
                /// no live device uses the set).
                pub static REAL: [AtomicPtr<c_void>; SETS] =
                    [const { AtomicPtr::new(std::ptr::null_mut()) }; SETS];
                pub unsafe extern "system" fn hook<const K: usize>($($arg: $ty),*) {
                    let _held = hold();
                    // SAFETY: REAL[K] is the driver's entry point of this
                    // very signature, set before a device hands out this hook
                    // and kept while any device that holds it lives.
                    let real: unsafe extern "system" fn($($ty),*) =
                        unsafe { std::mem::transmute(REAL[K].load(Ordering::Acquire)) };
                    unsafe { real($($arg),*) }
                }
                pub fn hook_for(set: usize) -> *const c_void {
                    match set {
                        0 => hook::<0> as *const c_void,
                        1 => hook::<1> as *const c_void,
                        2 => hook::<2> as *const c_void,
                        _ => hook::<3> as *const c_void,
                    }
                }
            }
        )*

        /// The wrapped commands.
        static COMMANDS: &[Command] = &[$(Command { name: $cname, real: &$name::REAL, hook: $name::hook_for }),*];

        /// The names of the wrapped commands.
        pub const NAMES: &[&str] = &[$($cname),*];
    };
}

guarded! {
    copy_buffer = "vkCmdCopyBuffer"(cb: vk::CommandBuffer, src: vk::Buffer, dst: vk::Buffer, n: u32, r: *const vk::BufferCopy);
    copy_image = "vkCmdCopyImage"(cb: vk::CommandBuffer, src: vk::Image, sl: vk::ImageLayout, dst: vk::Image, dl: vk::ImageLayout, n: u32, r: *const vk::ImageCopy);
    blit_image = "vkCmdBlitImage"(cb: vk::CommandBuffer, src: vk::Image, sl: vk::ImageLayout, dst: vk::Image, dl: vk::ImageLayout, n: u32, r: *const vk::ImageBlit, f: vk::Filter);
    copy_buffer_to_image = "vkCmdCopyBufferToImage"(cb: vk::CommandBuffer, src: vk::Buffer, dst: vk::Image, dl: vk::ImageLayout, n: u32, r: *const vk::BufferImageCopy);
    copy_image_to_buffer = "vkCmdCopyImageToBuffer"(cb: vk::CommandBuffer, src: vk::Image, sl: vk::ImageLayout, dst: vk::Buffer, n: u32, r: *const vk::BufferImageCopy);
    update_buffer = "vkCmdUpdateBuffer"(cb: vk::CommandBuffer, dst: vk::Buffer, off: vk::DeviceSize, size: vk::DeviceSize, data: *const c_void);
    fill_buffer = "vkCmdFillBuffer"(cb: vk::CommandBuffer, dst: vk::Buffer, off: vk::DeviceSize, size: vk::DeviceSize, data: u32);
    clear_color_image = "vkCmdClearColorImage"(cb: vk::CommandBuffer, img: vk::Image, l: vk::ImageLayout, c: *const vk::ClearColorValue, n: u32, r: *const vk::ImageSubresourceRange);
    clear_depth_stencil_image = "vkCmdClearDepthStencilImage"(cb: vk::CommandBuffer, img: vk::Image, l: vk::ImageLayout, c: *const vk::ClearDepthStencilValue, n: u32, r: *const vk::ImageSubresourceRange);
    clear_attachments = "vkCmdClearAttachments"(cb: vk::CommandBuffer, n: u32, a: *const vk::ClearAttachment, rn: u32, r: *const vk::ClearRect);
    resolve_image = "vkCmdResolveImage"(cb: vk::CommandBuffer, src: vk::Image, sl: vk::ImageLayout, dst: vk::Image, dl: vk::ImageLayout, n: u32, r: *const vk::ImageResolve);
    pipeline_barrier = "vkCmdPipelineBarrier"(cb: vk::CommandBuffer, s: vk::PipelineStageFlags, d: vk::PipelineStageFlags, f: vk::DependencyFlags, mn: u32, m: *const vk::MemoryBarrier<'static>, bn: u32, b: *const vk::BufferMemoryBarrier<'static>, iN: u32, i: *const vk::ImageMemoryBarrier<'static>);
    wait_events = "vkCmdWaitEvents"(cb: vk::CommandBuffer, en: u32, e: *const vk::Event, s: vk::PipelineStageFlags, d: vk::PipelineStageFlags, mn: u32, m: *const vk::MemoryBarrier<'static>, bn: u32, b: *const vk::BufferMemoryBarrier<'static>, iN: u32, i: *const vk::ImageMemoryBarrier<'static>);
    copy_query_pool_results = "vkCmdCopyQueryPoolResults"(cb: vk::CommandBuffer, q: vk::QueryPool, first: u32, n: u32, dst: vk::Buffer, off: vk::DeviceSize, stride: vk::DeviceSize, f: vk::QueryResultFlags);
    reset_query_pool = "vkCmdResetQueryPool"(cb: vk::CommandBuffer, q: vk::QueryPool, first: u32, n: u32);
    begin_render_pass = "vkCmdBeginRenderPass"(cb: vk::CommandBuffer, info: *const vk::RenderPassBeginInfo<'static>, c: vk::SubpassContents);
    next_subpass = "vkCmdNextSubpass"(cb: vk::CommandBuffer, c: vk::SubpassContents);
    end_render_pass = "vkCmdEndRenderPass"(cb: vk::CommandBuffer);
}

/// Whether a device on `info`'s adapter takes the guard: Vulkan on a Mesa
/// driver, unless `NFSU2_VK_META_GUARD=0`.
pub fn wanted(info: &wgpu::AdapterInfo) -> bool {
    if std::env::var("NFSU2_VK_META_GUARD").is_ok_and(|v| v.trim() == "0") {
        return false;
    }
    info.backend == wgpu::Backend::Vulkan && info.driver_info.contains("Mesa")
}

/// The hook sets in use and the guarded devices.
struct Registry {
    /// Per set: its live devices and the driver entry points it holds.
    sets: [(usize, Vec<usize>); SETS],
    /// Per live guarded device: its set and the driver's `vkDestroyDevice`.
    devices: Vec<(vk::Device, usize, vk::PFN_vkDestroyDevice)>,
}

static REGISTRY: Mutex<Registry> =
    Mutex::new(Registry { sets: [const { (0, Vec::new()) }; SETS], devices: Vec::new() });

fn registry() -> std::sync::MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Registry {
    /// A hook set for a device whose driver entry points (in `COMMANDS`
    /// order) are `reals`: the live set that holds the same ones, else a free
    /// set, filled with them. None when every set is held by other drivers.
    fn acquire(&mut self, reals: &[usize]) -> Option<usize> {
        let set = match self.sets.iter().position(|(users, held)| *users > 0 && held == reals) {
            Some(set) => set,
            None => {
                let set = self.sets.iter().position(|(users, _)| *users == 0)?;
                // No live device hands out this set's hooks: its entry
                // points can be replaced.
                for (command, &real) in COMMANDS.iter().zip(reals) {
                    command.real[set].store(real as *mut c_void, Ordering::Release);
                }
                self.sets[set].1 = reals.to_vec();
                set
            }
        };
        self.sets[set].0 += 1;
        Some(set)
    }

    fn release(&mut self, set: usize) {
        self.sets[set].0 -= 1;
    }
}

/// The wrapped `vkDestroyDevice`: destroys the device and frees its hook set
/// once no other device uses it.
unsafe extern "system" fn destroy_device(device: vk::Device, allocator: *const vk::AllocationCallbacks<'_>) {
    let entry = {
        let mut registry = registry();
        let at = registry.devices.iter().position(|(d, _, _)| *d == device);
        at.map(|at| registry.devices.swap_remove(at))
    };
    let Some((_, set, real)) = entry else {
        log::error!("meta guard: vkDestroyDevice of a device it does not know");
        return;
    };
    // SAFETY: the driver's own vkDestroyDevice of this device.
    unsafe { real(device, allocator) };
    registry().release(set);
}

/// The hook set `device` (opened by [`request_device`]) records through, or
/// None for a device opened the plain way.
pub fn guard_set(device: &wgpu::Device) -> Option<usize> {
    // SAFETY: the hal device is only read while `device` lives.
    let hal = unsafe { device.as_hal::<wgpu::hal::api::Vulkan>() }?;
    let raw = hal.raw_device();
    let table = raw.fp_v1_0().cmd_copy_buffer_to_image as *const c_void;
    let set = registry().devices.iter().find(|(d, _, _)| *d == raw.handle()).map(|e| e.1)?;
    let command = COMMANDS.iter().find(|c| c.name == "vkCmdCopyBufferToImage")?;
    ((command.hook)(set) == table).then_some(set)
}

/// The device and queue of `adapter`, opened as `wgpu::Adapter::request_device`
/// opens them on Vulkan, with the wrapped commands' entry points guarded.
/// `None` when the adapter is not a Vulkan one, or every hook set is held by
/// other drivers: the caller opens the device the plain way then.
pub fn request_device(
    adapter: &wgpu::Adapter,
    desc: &wgpu::DeviceDescriptor<'_>,
) -> Option<Result<(wgpu::Device, wgpu::Queue), wgpu::RequestDeviceError>> {
    use wgpu::hal::api::Vulkan;
    // SAFETY: the hal adapter is used only while `adapter` lives, and only
    // to open a device the way its own `open` does.
    let hal = unsafe { adapter.as_hal::<Vulkan>() }?;
    let instance = hal.shared_instance().raw_instance();
    let physical = hal.raw_physical_device();
    let features = desc.required_features;
    let extensions = hal.required_device_extensions(features);
    let mut phd_features = hal.physical_device_features(&extensions, features);
    let priorities = [1.0f32];
    let family = [vk::DeviceQueueCreateInfo::default().queue_family_index(0).queue_priorities(&priorities)];
    let names: Vec<*const std::ffi::c_char> = extensions.iter().map(|s| s.as_ptr()).collect();
    let info = vk::DeviceCreateInfo::default().queue_create_infos(&family).enabled_extension_names(&names);
    let info = phd_features.add_to_device_create(info);
    // SAFETY: the create info is the one wgpu-hal's `open` builds.
    let created = match unsafe { instance.create_device(physical, &info, None) } {
        Ok(created) => created,
        Err(e) => {
            log::warn!("meta guard: vkCreateDevice failed ({e}); the plain way");
            return None;
        }
    };
    let raw = created.handle();
    let gdpa = instance.fp_v1_0().get_device_proc_addr;
    // SAFETY: vkGetDeviceProcAddr of this device for a NUL-terminated name.
    let lookup = |name: &CStr| unsafe { gdpa(raw, name.as_ptr()) }.map_or(std::ptr::null(), |f| f as *const c_void);
    let reals: Vec<usize> = COMMANDS
        .iter()
        .map(|c| {
            let name = std::ffi::CString::new(c.name).expect("a command name");
            lookup(&name) as usize
        })
        .collect();
    let set = {
        let mut registry = registry();
        match registry.acquire(&reals) {
            Some(set) => {
                registry.devices.push((raw, set, created.fp_v1_0().destroy_device));
                set
            }
            None => {
                drop(registry);
                // SAFETY: nothing else holds the device yet.
                unsafe { created.destroy_device(None) };
                log::warn!("meta guard: every hook set is held by another Vulkan driver; the plain way");
                return None;
            }
        }
    };
    // SAFETY: every pointer comes from the driver's vkGetDeviceProcAddr for
    // this device; a wrapped one is swapped for its hook of the same
    // signature in the device's set (vkDestroyDevice for the one that frees
    // the set).
    let device = unsafe {
        ash::Device::load_with(
            |name| {
                let real = lookup(name);
                if real.is_null() {
                    return real;
                }
                if name.to_bytes() == b"vkDestroyDevice" {
                    return destroy_device as *const c_void;
                }
                match COMMANDS.iter().find(|c| name.to_bytes() == c.name.as_bytes()) {
                    Some(command) => (command.hook)(set),
                    None => real,
                }
            },
            raw,
        )
    };
    // SAFETY: `device` was made from this adapter with these extensions and
    // features, on queue family 0, queue 0 (as `open` does).
    let open = unsafe {
        hal.device_from_raw(device, None, &extensions, features, &desc.required_limits, &desc.memory_hints, 0, 0)
    };
    drop(hal);
    let open = match open {
        Ok(open) => open,
        Err(e) => {
            // A failure after wgpu-hal took the device destroyed it through
            // the wrapped vkDestroyDevice; before that, it is still ours.
            let entry = {
                let mut registry = registry();
                let at = registry.devices.iter().position(|(d, _, _)| *d == raw);
                at.map(|at| registry.devices.swap_remove(at))
            };
            if let Some((_, set, _)) = entry {
                // SAFETY: nothing else holds the device.
                unsafe { created.destroy_device(None) };
                registry().release(set);
            }
            log::warn!("meta guard: opening the hal device failed ({e:?}); the plain way");
            return None;
        }
    };
    // SAFETY: the hal device was opened from this adapter's hal adapter.
    Some(unsafe { adapter.create_device_from_hal(open, desc) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Gpu;

    /// Uploads a small texture on `gpu` and waits for it.
    fn upload(gpu: &Gpu) {
        let size = wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 };
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        gpu.queue.write_texture(
            texture.as_image_copy(),
            &[0x7f; 64],
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(16), rows_per_image: Some(4) },
            size,
        );
        gpu.queue.submit([]);
        gpu.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    }

    /// On a Mesa Vulkan driver the game's device takes the guard: a texture
    /// upload recorded on it runs its copy through the lock. Elsewhere (another
    /// driver or backend) the device is the plain one and nothing is guarded.
    #[test]
    fn a_mesa_device_records_its_copies_under_the_guard() {
        let gpu = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
        let mesa = wanted(&gpu.adapter.get_info());
        let before = GUARDED_CALLS.load(Ordering::Relaxed);
        upload(&gpu);
        let guarded = GUARDED_CALLS.load(Ordering::Relaxed) > before;
        assert_eq!(guarded, mesa, "guarded commands on a {} device", gpu.adapter.get_info().driver_info);
        assert_eq!(guard_set(&gpu.device).is_some(), mesa, "the device's table holds the hooks");
    }

    /// A device opened after the first instance and device are dropped (the
    /// driver may be unloaded and loaded again at another address) is
    /// guarded as well: its table holds the hooks and its copies count.
    #[test]
    fn a_device_opened_after_the_first_instance_is_dropped_is_guarded_too() {
        let first = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
        let mesa = wanted(&first.adapter.get_info());
        upload(&first);
        assert_eq!(guard_set(&first.device).is_some(), mesa, "the first device is guarded");
        let entry = |gpu: &Gpu| guard_set(&gpu.device).map(|set| registry().sets[set].1.clone());
        let before_drop = entry(&first);
        drop(first);
        let second = pollster::block_on(Gpu::new(None, Gpu::new_instance())).unwrap();
        let before = GUARDED_CALLS.load(Ordering::Relaxed);
        upload(&second);
        let guarded = GUARDED_CALLS.load(Ordering::Relaxed) - before;
        assert_eq!(guard_set(&second.device).is_some(), mesa, "the second device is guarded");
        assert_eq!(guarded > 0, mesa, "{guarded} guarded calls on the second device");
        // Run alone, the driver is unloaded with the first instance and may
        // come back at another address: the case this test is for.
        eprintln!("driver entry points moved between the devices: {}", before_drop != entry(&second));
    }

    static CALLS_A: AtomicUsize = AtomicUsize::new(0);
    static CALLS_B: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "system" fn end_a(_: vk::CommandBuffer) {
        CALLS_A.fetch_add(1, Ordering::Relaxed);
    }
    unsafe extern "system" fn end_b(_: vk::CommandBuffer) {
        CALLS_B.fetch_add(1, Ordering::Relaxed);
    }

    /// Fake driver entry points: distinct per driver, `vkCmdEndRenderPass`
    /// the given counter.
    fn driver(base: usize, end: unsafe extern "system" fn(vk::CommandBuffer)) -> Vec<usize> {
        COMMANDS
            .iter()
            .enumerate()
            .map(|(i, c)| if c.name == "vkCmdEndRenderPass" { end as usize } else { base + 16 * i })
            .collect()
    }

    /// Calls `vkCmdEndRenderPass` through the hook of `set`.
    fn end_through(set: usize) {
        let command = COMMANDS.iter().find(|c| c.name == "vkCmdEndRenderPass").unwrap();
        // SAFETY: the hook of vkCmdEndRenderPass; its set holds a counter
        // of the same signature.
        let hook: unsafe extern "system" fn(vk::CommandBuffer) = unsafe { std::mem::transmute((command.hook)(set)) };
        unsafe { hook(vk::CommandBuffer::null()) };
    }

    /// The driver unloaded with its last device and loaded again at another
    /// address takes a hook set holding its new entry points; two drivers
    /// live at once have one set each; devices of one driver share a set.
    #[test]
    fn a_driver_loaded_again_at_another_address_gets_a_hook_set() {
        let (a, b) = (driver(0x10_0000, end_a), driver(0x20_0000, end_b));
        let first = registry().acquire(&a).unwrap();
        end_through(first);
        assert_eq!(CALLS_A.load(Ordering::Relaxed), 1);
        registry().release(first);

        let again = registry().acquire(&b).unwrap();
        end_through(again);
        assert_eq!((CALLS_A.load(Ordering::Relaxed), CALLS_B.load(Ordering::Relaxed)), (1, 1));

        let other = registry().acquire(&a).unwrap();
        assert_ne!(other, again, "two drivers at once, two sets");
        end_through(other);
        end_through(again);
        assert_eq!((CALLS_A.load(Ordering::Relaxed), CALLS_B.load(Ordering::Relaxed)), (2, 2));

        let shared = registry().acquire(&b).unwrap();
        assert_eq!(shared, again, "devices of one driver share a set");
        for set in [other, again, shared] {
            registry().release(set);
        }
    }
}
