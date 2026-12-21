//! The game's global allocator (clone choice): mimalloc
//! by default, the system allocator on machines with little memory. Nothing of the original: SPEED2.EXE uses its own pools over the
//! MSVC heap; this only changes how fast the clone's loaders get memory.
//!
//! A global allocator cannot be swapped once memory is handed out, so
//! [`GameAlloc`] picks its mode at the process's very first allocation
//! (before `main`, on one thread), without allocating itself, and keeps it
//! for the process's life: every block is freed by the allocator that gave
//! it.
//!
//! * `fast` (the default): mimalloc with its defaults (v3). Loads about
//!   half of plain glibc's (as fast as glibc with huge pages), at +170 MB
//!   peak in free roam, +450 MB in a race, ~+0.8–1.3 GB over the
//!   transitions bench (README "Performance", 2026-10-31).
//! * `system`: the platform's allocator (glibc's on Linux, then with huge
//!   pages through `main`'s re-exec). What a machine with little memory
//!   gets: on Linux it measured the leanest by far and loads as fast.
//! * `lean`: mimalloc with its memory-saving options (purge freed memory at
//!   once, no transparent huge pages, arenas committed on demand; each left
//!   alone when its own `MIMALLOC_*` variable is set). Only on request:
//!   measured −150…−250 MB against fast but still +300 MB over system in a
//!   race, and the slowest loads.
//!
//! `NFSU2_ALLOC=fast|lean|system` forces one; otherwise (`auto`) the
//! machine decides: below [`LEAN_TOTAL_MB`] / [`LEAN_AVAILABLE_MB`] system,
//! else fast.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

/// Below this much physical memory the system allocator is used. 10 GiB
/// covers every "8 GB" laptop (they report 7.2–7.8 GiB, an integrated GPU
/// taking its share from the same memory) and leaves 12/16 GB machines on
/// fast: fast's extra (+0.17 GB free roam, +0.45 GB a race, +0.8–1.3 GB
/// over the transitions bench, README) is 2–16 % of 8 GB, enough with a
/// browser open to push such a machine into swap, which costs far more
/// than mimalloc saves.
pub const LEAN_TOTAL_MB: u64 = 10 * 1024;
/// Or when less than this is available at start (fast's peak over the
/// transitions bench is ~2.5 GB; the GPU driver and the OS want room too).
pub const LEAN_AVAILABLE_MB: u64 = 4 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    System = 1,
    Lean = 2,
    Fast = 3,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::System => "system",
            Mode::Lean => "lean",
            Mode::Fast => "fast",
        }
    }
    fn from_u8(v: u8) -> Mode {
        match v {
            1 => Mode::System,
            2 => Mode::Lean,
            _ => Mode::Fast,
        }
    }
}

static MODE: AtomicU8 = AtomicU8::new(0);
/// What the choice saw (MB; 0 unknown) and whether NFSU2_ALLOC named it.
static TOTAL_MB: AtomicU64 = AtomicU64::new(0);
static AVAILABLE_MB: AtomicU64 = AtomicU64::new(0);
static FORCED: AtomicU8 = AtomicU8::new(0);

/// The allocator mode of this process (decided on first use).
pub fn mode() -> Mode {
    Mode::from_u8(mode_u8())
}

/// "fast (auto: 61 GB RAM, 43 GB available)" for the log and the benches.
pub fn describe() -> String {
    let m = mode();
    let gb = |mb: u64| if mb == 0 { "?".to_string() } else { format!("{:.1}", mb as f64 / 1024.0) };
    let how = if FORCED.load(Relaxed) != 0 { "NFSU2_ALLOC" } else { "auto" };
    format!("{} ({how}: {} GB RAM, {} GB available)", m.name(), gb(TOTAL_MB.load(Relaxed)), gb(AVAILABLE_MB.load(Relaxed)))
}

#[inline]
fn mode_u8() -> u8 {
    let m = MODE.load(Relaxed);
    if m != 0 { m } else { decide() }
}

#[cold]
fn decide() -> u8 {
    #[cfg(all(windows, target_env = "gnu"))]
    thread_end::keep();
    #[cfg(feature = "dev-harness")]
    if env(c"NFSU2_ALLOC_COUNT").is_some_and(|v| v == b"1") {
        counting::ON.store(true, Relaxed);
    }
    let m = choose();
    if m == Mode::Lean {
        lean_options();
    }
    // Before main only one thread runs; should two race anyway, the first
    // stored choice wins for both (they read the same machine).
    match MODE.compare_exchange(0, m as u8, Relaxed, Relaxed) {
        Ok(_) => m as u8,
        Err(prev) => prev,
    }
}

/// mimalloc's end of a thread in the Windows GNU build
/// (x86_64-pc-windows-gnu, the one the releases ship). mimalloc learns of a
/// thread's end from TLS callbacks it places with MSVC-only pragmas
/// (`#pragma const_seg(".CRT$XLB")` / `(".CRT$XLY")`, libmimalloc-sys
/// 0.1.49 c_src/mimalloc/v3/src/prim/windows/prim.c); GCC ignores them, so
/// in this build `_mi_thread_done` never ran: every thread that ended kept
/// its heap, its pages never reused and the blocks other threads freed into
/// them never collected. The shops build each previewed car on a thread of
/// its own and free the old cars on short threads, so each part or colour
/// looked at kept ~30 MB committed for good (the Windows build under Wine:
/// +30 MB committed, +11 MB resident a preview; flat with NFSU2_ALLOC=system
/// and in the Linux build), until Windows refused more (issue #678). The
/// callback is placed here the way Rust's std places its own (a
/// `.CRT$XL*` section, which the MinGW linker keeps and sorts by name):
/// `.CRT$XLY`, after std's thread-local destructors (`.CRT$XLB`) have freed
/// their memory, calling mimalloc's public `mi_thread_done`. An MSVC build
/// has mimalloc's own callbacks and needs none.
#[cfg(all(windows, target_env = "gnu"))]
mod thread_end {
    use super::{MODE, Mode, Relaxed};
    use std::ffi::c_void;

    unsafe extern "C" {
        fn mi_thread_done();
        /// The image's TLS directory (the MinGW runtime's tlssup), which
        /// lists the `.CRT$XL*` callbacks.
        static _tls_used: u8;
    }

    const DLL_THREAD_DETACH: u32 = 3;

    unsafe extern "system" fn on_tls(_module: *mut c_void, reason: u32, _reserved: *mut c_void) {
        let m = MODE.load(Relaxed);
        if reason == DLL_THREAD_DETACH && m != 0 && m != Mode::System as u8 {
            // SAFETY: mimalloc's thread end on the thread that ends; it
            // returns at once on a thread it never set up.
            unsafe { mi_thread_done() };
        }
    }

    #[used]
    #[unsafe(link_section = ".CRT$XLY")]
    static CALLBACK: unsafe extern "system" fn(*mut c_void, u32, *mut c_void) = on_tls;

    /// Keeps the callback and the TLS directory in the image (read once,
    /// from the allocator's first call).
    pub(super) fn keep() {
        // SAFETY: plain reads of two statics.
        unsafe {
            std::ptr::from_ref(&CALLBACK).read_volatile();
            (&raw const _tls_used).read_volatile();
        }
    }
}

/// The mode for these values (`forced` NFSU2_ALLOC's value, if any).
pub fn pick(forced: Option<&[u8]>, total_mb: u64, available_mb: u64) -> Mode {
    match forced {
        Some(b"fast") => return Mode::Fast,
        Some(b"lean") => return Mode::Lean,
        Some(b"system") => return Mode::System,
        _ => {}
    }
    if (total_mb != 0 && total_mb < LEAN_TOTAL_MB) || (available_mb != 0 && available_mb < LEAN_AVAILABLE_MB) { Mode::System } else { Mode::Fast }
}

fn choose() -> Mode {
    let forced = env(c"NFSU2_ALLOC");
    let (total, available) = memory_mb();
    TOTAL_MB.store(total, Relaxed);
    AVAILABLE_MB.store(available, Relaxed);
    let m = pick(forced, total, available);
    if forced.is_some_and(|f| matches!(f, b"fast" | b"lean" | b"system")) {
        FORCED.store(1, Relaxed);
    }
    m
}

/// An environment variable's bytes without allocating (the C runtime's
/// getenv; nothing else runs yet).
fn env(name: &std::ffi::CStr) -> Option<&'static [u8]> {
    unsafe extern "C" {
        fn getenv(name: *const std::ffi::c_char) -> *const std::ffi::c_char;
    }
    // SAFETY: a NUL-terminated name; the result is the environment's own
    // string, which nothing changes before main.
    let p = unsafe { getenv(name.as_ptr()) };
    (!p.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(p) }.to_bytes())
}

// mimalloc v3's option numbers (libmimalloc-sys 0.1.49, c_src/mimalloc/v3
// include/mimalloc.h `mi_option_e`).
const MI_ARENA_EAGER_COMMIT: i32 = 4;
const MI_ALLOW_LARGE_OS_PAGES: i32 = 6;
const MI_PURGE_DELAY: i32 = 15;
const MI_ALLOW_THP: i32 = 43;

unsafe extern "C" {
    fn mi_option_set(option: i32, value: std::ffi::c_long);
}

/// The lean mode's options, set before mimalloc hands out its first block
/// (each read when it is first needed); a `MIMALLOC_*` variable wins.
fn lean_options() {
    for (opt, var, value) in [
        (MI_PURGE_DELAY, c"MIMALLOC_PURGE_DELAY", 0),
        (MI_ALLOW_THP, c"MIMALLOC_ALLOW_THP", 0),
        (MI_ALLOW_LARGE_OS_PAGES, c"MIMALLOC_ALLOW_LARGE_OS_PAGES", 0),
        (MI_ARENA_EAGER_COMMIT, c"MIMALLOC_ARENA_EAGER_COMMIT", 0),
    ] {
        if env(var).is_none() {
            // SAFETY: a plain option store, valid at any time.
            unsafe { mi_option_set(opt, value) };
        }
    }
}

/// Physical memory and what is available now, in MB (0 when unknown).
#[cfg(any(target_os = "linux", target_os = "android"))]
fn memory_mb() -> (u64, u64) {
    // /proc/meminfo read into a stack buffer (MemAvailable counts the page
    // cache the kernel can drop, which sysinfo's freeram does not).
    let mut buf = [0u8; 4096];
    // SAFETY: plain open/read/close into a buffer of ours.
    let n = unsafe {
        let fd = libc::open(c"/proc/meminfo".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return (0, 0);
        }
        let n = libc::read(fd, buf.as_mut_ptr().cast(), buf.len());
        libc::close(fd);
        n
    };
    if n <= 0 {
        return (0, 0);
    }
    let text = &buf[..n as usize];
    let field = |key: &[u8]| -> u64 {
        text.split(|&b| b == b'\n')
            .find(|l| l.starts_with(key))
            .map(|l| l[key.len()..].iter().filter(|b| b.is_ascii_digit()).fold(0u64, |a, &b| a * 10 + (b - b'0') as u64))
            .unwrap_or(0)
            / 1024
    };
    (field(b"MemTotal:"), field(b"MemAvailable:"))
}

#[cfg(target_os = "macos")]
fn memory_mb() -> (u64, u64) {
    let mut total: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    // SAFETY: sysctl into a u64 of ours.
    let rc = unsafe { libc::sysctlbyname(c"hw.memsize".as_ptr(), (&raw mut total).cast(), &mut len, std::ptr::null_mut(), 0) };
    // Available memory is not one number on macOS (compressed memory); the
    // total decides there.
    (if rc == 0 { total / (1024 * 1024) } else { 0 }, 0)
}

#[cfg(windows)]
fn memory_mb() -> (u64, u64) {
    #[repr(C)]
    struct MemoryStatusEx {
        length: u32,
        memory_load: u32,
        total_phys: u64,
        avail_phys: u64,
        total_page_file: u64,
        avail_page_file: u64,
        total_virtual: u64,
        avail_virtual: u64,
        avail_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(buffer: *mut MemoryStatusEx) -> i32;
    }
    // SAFETY: a zeroed struct with its length set, as the API asks.
    let mut s: MemoryStatusEx = unsafe { std::mem::zeroed() };
    s.length = std::mem::size_of::<MemoryStatusEx>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut s) } == 0 {
        return (0, 0);
    }
    (s.total_phys / (1024 * 1024), s.avail_phys / (1024 * 1024))
}

#[cfg(not(any(target_os = "linux", target_os = "android", target_os = "macos", windows)))]
fn memory_mb() -> (u64, u64) {
    (0, 0)
}

/// The process's memory, bytes (0 where the system does not tell).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessMemory {
    /// In physical memory now (Linux VmRSS, Windows working set).
    pub resident: u64,
    /// The most it was in physical memory (VmHWM, peak working set).
    pub peak_resident: u64,
    /// Private memory: what the process asked the system for and holds
    /// on its own (Linux RssAnon, Windows private commit). On Windows it
    /// is what the commit limit counts.
    pub private: u64,
}

impl ProcessMemory {
    /// "resident 2104 MB (peak 2390 MB), private 1890 MB" (on Windows the
    /// working set and the private commit).
    pub fn describe(&self) -> String {
        let mb = |b: u64| b / (1024 * 1024);
        format!(
            "resident {} MB (peak {} MB), private {} MB",
            mb(self.resident),
            mb(self.peak_resident),
            mb(self.private)
        )
    }
}

/// The process's memory now, without allocating (safe to call when an
/// allocation has just failed). None where it cannot be read.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn process_memory() -> Option<ProcessMemory> {
    let mut buf = [0u8; 8192];
    // SAFETY: plain open/read/close into a buffer of ours.
    let n = unsafe {
        let fd = libc::open(c"/proc/self/status".as_ptr(), libc::O_RDONLY | libc::O_CLOEXEC);
        if fd < 0 {
            return None;
        }
        let n = libc::read(fd, buf.as_mut_ptr().cast(), buf.len());
        libc::close(fd);
        n
    };
    if n <= 0 {
        return None;
    }
    let text = &buf[..n as usize];
    let kb = |key: &[u8]| -> u64 {
        text.split(|&b| b == b'\n')
            .find(|l| l.starts_with(key))
            .map(|l| l[key.len()..].iter().filter(|b| b.is_ascii_digit()).fold(0u64, |a, &b| a * 10 + (b - b'0') as u64))
            .unwrap_or(0)
            * 1024
    };
    Some(ProcessMemory { resident: kb(b"VmRSS:"), peak_resident: kb(b"VmHWM:"), private: kb(b"RssAnon:") })
}

#[cfg(windows)]
pub fn process_memory() -> Option<ProcessMemory> {
    #[repr(C)]
    #[derive(Default)]
    struct Counters {
        cb: u32,
        page_fault_count: u32,
        peak_working_set_size: usize,
        working_set_size: usize,
        quota_peak_paged_pool_usage: usize,
        quota_paged_pool_usage: usize,
        quota_peak_non_paged_pool_usage: usize,
        quota_non_paged_pool_usage: usize,
        pagefile_usage: usize,
        peak_pagefile_usage: usize,
        private_usage: usize,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, cb: u32) -> i32;
    }
    let mut c = Counters { cb: std::mem::size_of::<Counters>() as u32, ..Default::default() };
    // SAFETY: the process's own pseudo handle and a struct of ours with its
    // size set (PROCESS_MEMORY_COUNTERS_EX).
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } == 0 {
        return None;
    }
    Some(ProcessMemory {
        resident: c.working_set_size as u64,
        peak_resident: c.peak_working_set_size as u64,
        private: c.private_usage as u64,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "android", windows)))]
pub fn process_memory() -> Option<ProcessMemory> {
    None
}

/// The machine's physical memory and what is available now, in MB (0 when
/// unknown).
pub fn machine_memory_mb() -> (u64, u64) {
    memory_mb()
}

unsafe extern "C" {
    fn mi_collect(force: bool);
}

/// The allocator's free memory given back to the system where it can (a
/// measuring aid: the soak's samples then show what is in use).
pub fn collect() {
    if mode() != Mode::System {
        // SAFETY: mimalloc's collect, valid at any time.
        unsafe { mi_collect(true) };
    }
}

/// What runs when an allocation fails ([`on_allocation_failure`]), once.
static FAILURE_HOOK: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// Set by the first failure: the hook runs once a process.
static FAILED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Memory held back for the hook ([`RESERVE`] bytes), freed when an
/// allocation fails so that the hook's own small allocations (the report's
/// text, the log's line) still find memory.
static RESERVE_BLOCK: std::sync::atomic::AtomicPtr<u8> = std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());
const RESERVE: usize = 8 * 1024 * 1024;

fn reserve_layout() -> Layout {
    Layout::from_size_align(RESERVE, 4096).expect("the reserve's layout")
}

/// `hook(size)` runs when an allocation of `size` bytes fails, once a
/// process, before the allocator hands back nothing (and the standard
/// library ends the process with "memory allocation of … bytes failed").
/// Sets aside the reserve the hook gets.
pub fn on_allocation_failure(hook: fn(usize)) {
    FAILURE_HOOK.store(hook as usize, Relaxed);
    if RESERVE_BLOCK.load(Relaxed).is_null() {
        // SAFETY: a non-zero layout; the block is written so that its
        // pages are committed (a failure frees memory the system counts).
        unsafe {
            let p = GameAlloc.alloc(reserve_layout());
            if !p.is_null() {
                for i in (0..RESERVE).step_by(4096) {
                    p.add(i).write_volatile(1);
                }
                RESERVE_BLOCK.store(p, Relaxed);
            }
        }
    }
}

/// An allocation of `size` bytes failed: the reserve freed and the hook
/// run, the first time only (an allocation inside the hook that fails
/// returns at once).
#[cold]
#[inline(never)]
fn allocation_failed(size: usize) {
    if FAILED.swap(true, Relaxed) {
        return;
    }
    let p = RESERVE_BLOCK.swap(std::ptr::null_mut(), Relaxed);
    if !p.is_null() {
        // SAFETY: the block `on_allocation_failure` took with this layout.
        unsafe { GameAlloc.dealloc(p, reserve_layout()) };
    }
    let hook = FAILURE_HOOK.load(Relaxed);
    if hook != 0 {
        // SAFETY: stored from a `fn(usize)` by `on_allocation_failure`.
        let hook: fn(usize) = unsafe { std::mem::transmute::<usize, fn(usize)>(hook) };
        hook(size);
    }
}

/// The developer harness's count of the bytes the game holds
/// (`NFSU2_ALLOC_COUNT=1`, read at the first allocation so every block is
/// counted from the start): what the program has allocated and not freed,
/// without what the allocator keeps for reuse (the memory soak's measure of
/// a leak). Off, it costs one relaxed load per call.
#[cfg(feature = "dev-harness")]
pub mod counting {
    use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
    pub(super) static ON: AtomicBool = AtomicBool::new(false);
    static LIVE: AtomicI64 = AtomicI64::new(0);

    #[inline]
    pub(super) fn add(bytes: i64) {
        if ON.load(Relaxed) {
            LIVE.fetch_add(bytes, Relaxed);
        }
    }

    /// The bytes held now; None when the count is off.
    pub fn live() -> Option<i64> {
        ON.load(Relaxed).then(|| LIVE.load(Relaxed))
    }
}

/// mimalloc (fast or lean) or the system allocator, as [`mode`] decided.
pub struct GameAlloc;

// SAFETY: every call goes to the one allocator the process's mode names,
// so each block is resized and freed by the allocator that gave it.
unsafe impl GlobalAlloc for GameAlloc {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { if mode_u8() == Mode::System as u8 { System.alloc(layout) } else { mimalloc::MiMalloc.alloc(layout) } };
        if p.is_null() {
            allocation_failed(layout.size());
        } else {
            #[cfg(feature = "dev-harness")]
            counting::add(layout.size() as i64);
        }
        p
    }
    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { if mode_u8() == Mode::System as u8 { System.alloc_zeroed(layout) } else { mimalloc::MiMalloc.alloc_zeroed(layout) } };
        if p.is_null() {
            allocation_failed(layout.size());
        } else {
            #[cfg(feature = "dev-harness")]
            counting::add(layout.size() as i64);
        }
        p
    }
    #[inline]
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        #[cfg(feature = "dev-harness")]
        counting::add(-(layout.size() as i64));
        unsafe { if mode_u8() == Mode::System as u8 { System.dealloc(ptr, layout) } else { mimalloc::MiMalloc.dealloc(ptr, layout) } }
    }
    #[inline]
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { if mode_u8() == Mode::System as u8 { System.realloc(ptr, layout, new_size) } else { mimalloc::MiMalloc.realloc(ptr, layout, new_size) } };
        if p.is_null() {
            allocation_failed(new_size);
        } else {
            #[cfg(feature = "dev-harness")]
            counting::add(new_size as i64 - layout.size() as i64);
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_machine_picks_the_mode() {
        assert_eq!(pick(None, 61 * 1024, 43 * 1024), Mode::Fast);
        assert_eq!(pick(None, 16 * 1024, 9 * 1024), Mode::Fast);
        assert_eq!(pick(None, 7800, 5000), Mode::System, "an 8 GB laptop");
        assert_eq!(pick(None, 32 * 1024, 2000), Mode::System, "little available");
        assert_eq!(pick(None, 16 * 1024, 0), Mode::Fast, "available unknown (macOS)");
        assert_eq!(pick(None, 0, 0), Mode::Fast, "nothing known");
        assert_eq!(pick(Some(b"system"), 61 * 1024, 43 * 1024), Mode::System);
        assert_eq!(pick(Some(b"fast"), 4096, 1000), Mode::Fast);
        assert_eq!(pick(Some(b"lean"), 61 * 1024, 43 * 1024), Mode::Lean);
        assert_eq!(pick(Some(b"bogus"), 4096, 1000), Mode::System);
        assert_eq!(pick(Some(b"auto"), 61 * 1024, 43 * 1024), Mode::Fast);
    }

    #[test]
    fn the_process_memory_is_read() {
        let m = process_memory();
        if cfg!(any(target_os = "linux", windows)) {
            let m = m.expect("the process's memory");
            assert!(m.resident > 1024 * 1024 && m.peak_resident >= m.resident && m.private > 0, "{m:?}");
            assert!(m.describe().starts_with("resident "), "{}", m.describe());
        }
    }

    #[test]
    fn this_machine_is_read() {
        let (total, available) = memory_mb();
        if cfg!(any(target_os = "linux", windows)) {
            assert!(total > 512 && available > 0 && available <= total, "{total} {available}");
        }
    }
}
