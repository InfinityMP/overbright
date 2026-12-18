//! AV1 decoding with rav1d (the Rust port of dav1d; BSD-2-Clause), through its dav1d-compatible C interface: the one
//! place in this crate that calls it. [`Decoder`] takes the video packets of a container in order and hands the pictures
//! back in display order, as 8-bit RGBA with the stream's own range and matrix ([`super::yuv`]).
//!
//! The decoder runs on the thread that made it (the movie's worker thread). Every call is [`guarded`]: a panic inside
//! rav1d is an error for this file, not the game's. Input limits: the frame size limit ([`Limits::max_pixels`]) is
//! rav1d's own `frame_size_limit`, and a packet is never larger than [`Limits::max_packet_bytes`].

use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr::NonNull;

use rav1d::Dav1dResult;
use rav1d::include::dav1d::data::Dav1dData;
use rav1d::include::dav1d::dav1d::{Dav1dContext, Dav1dSettings};
use rav1d::include::dav1d::picture::Dav1dPicture;
use rav1d::src::lib::{
    dav1d_close, dav1d_data_create, dav1d_data_unref, dav1d_default_settings, dav1d_get_picture, dav1d_open,
    dav1d_picture_unref, dav1d_send_data,
};

use super::yuv::{self, Layout, Matrix, Planes};
use super::{Limits, Res, guarded};

/// What the decoder takes in: the threads rav1d may use (0: its own choice) and the limits.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    pub threads: i32,
    /// Frames decoded at once (1 keeps the delay at one frame; more use more cores for the same stream).
    pub frame_delay: i32,
    pub limits: Limits,
}

/// One decoded, shown picture as RGBA.
pub struct Picture {
    pub width: usize,
    pub height: usize,
    /// The index the packet carried (`Decoder::decode`'s `tag`).
    pub tag: i64,
    /// The stream's matrix and range (the log and the Studio check say them).
    pub matrix: Matrix,
    pub full_range: bool,
    pub bits: u32,
    pub layout: Layout,
    /// Rows bottom-up (the order the original's movie texture takes), 8-bit, alpha 255.
    pub rgba: Vec<u8>,
}

pub struct Decoder {
    ctx: Option<Dav1dContext>,
    flip: bool,
    limits: Limits,
    /// rav1d's count of panics it caught (Overbright's patch, third_party/rav1d/OVERBRIGHT.md) when this decoder began: more
    /// than that is a decoder that failed inside and is not used again.
    panics_at: usize,
}

fn rav1d_panics() -> usize {
    rav1d::src::lib::CAUGHT_PANICS.load(std::sync::atomic::Ordering::SeqCst)
}

// The context is only used by the thread that owns the decoder; rav1d's own threads sit behind it.
// (Dav1dContext is an Arc inside; moving the decoder to its worker thread before use is all that is done.)
unsafe impl Send for Decoder {}

/// dav1d's "try again" (a negative errno).
fn eagain() -> i32 {
    -(libc_eagain())
}

#[cfg(unix)]
fn libc_eagain() -> i32 {
    libc::EAGAIN
}
#[cfg(not(unix))]
fn libc_eagain() -> i32 {
    // mingw's errno.h: EAGAIN is 11, which rav1d's `libc::EAGAIN` is on Windows targets too.
    11
}

fn code(r: Dav1dResult) -> i32 {
    r.0
}

fn describe(c: i32) -> String {
    match -c {
        22 => "the data is not valid AV1".into(),
        12 => "out of memory".into(),
        92 | 38 => "this AV1 stream uses a feature the decoder does not have".into(),
        n => format!("decoder error {n}"),
    }
}

impl Decoder {
    /// A decoder for one stream. `flip`: [`Picture::rgba`] rows bottom-up.
    pub fn new(cfg: &Config, flip: bool) -> Res<Decoder> {
        guarded("the AV1 decoder", || {
            let mut settings = MaybeUninit::<Dav1dSettings>::uninit();
            // SAFETY: `dav1d_default_settings` writes the whole struct.
            unsafe { dav1d_default_settings(NonNull::new(settings.as_mut_ptr()).unwrap()) };
            // SAFETY: initialised by the call above.
            let mut s = unsafe { settings.assume_init() };
            s.n_threads = cfg.threads;
            s.max_frame_delay = cfg.frame_delay;
            s.apply_grain = 1;
            s.all_layers = 0;
            s.operating_point = 0;
            s.frame_size_limit = u32::try_from(cfg.limits.max_pixels).unwrap_or(u32::MAX);
            s.strict_std_compliance = 0;
            s.output_invisible_frames = 0;
            // No log lines of the decoder's own on stderr: the errors come back as results.
            // SAFETY: an all-zero logger is "no callback".
            s.logger = unsafe { std::mem::zeroed() };
            let mut ctx: Option<Dav1dContext> = None;
            // SAFETY: both pointers are valid for the call.
            let r = unsafe { dav1d_open(NonNull::new(&mut ctx), NonNull::new(&mut s)) };
            if code(r) < 0 || ctx.is_none() {
                return Err(format!("the AV1 decoder did not start ({})", describe(code(r))));
            }
            Ok(Decoder { ctx, flip, limits: cfg.limits, panics_at: rav1d_panics() })
        })
    }

    /// Sends one packet (a temporal unit) and calls `out` with every picture that is ready. `tag` comes back on the
    /// picture it produced.
    pub fn decode(&mut self, packet: &[u8], tag: i64, out: &mut dyn FnMut(Picture)) -> Res<()> {
        if packet.is_empty() {
            return Ok(());
        }
        if packet.len() > self.limits.max_packet_bytes {
            return Err(format!("a packet of {} bytes (over the {}-byte limit)", packet.len(), self.limits.max_packet_bytes));
        }
        if self.failed_inside() {
            return Err("the AV1 decoder failed on this file earlier (it is damaged or not valid)".into());
        }
        let (ctx, flip) = (self.ctx.as_ref(), self.flip);
        let r = guarded("the AV1 decoder", || {
            let mut data = Dav1dData::default();
            // SAFETY: `data` is valid to write; the returned buffer holds `len` bytes.
            let p = unsafe { dav1d_data_create(NonNull::new(&mut data), packet.len()) };
            if p.is_null() {
                return Err("out of memory".into());
            }
            // SAFETY: `p` is the start of a buffer of `packet.len()` bytes.
            unsafe { std::ptr::copy_nonoverlapping(packet.as_ptr(), p, packet.len()) };
            data.m.timestamp = tag;
            loop {
                if data.sz > 0 {
                    // SAFETY: `ctx` is from `dav1d_open`, `data` is initialised.
                    let r = code(unsafe { dav1d_send_data(ctx.cloned(), NonNull::new(&mut data)) });
                    if r < 0 && r != eagain() {
                        // SAFETY: `data` is initialised.
                        unsafe { dav1d_data_unref(NonNull::new(&mut data)) };
                        return Err(describe(r));
                    }
                }
                let mut pic = Dav1dPicture::default();
                // SAFETY: as above; `pic` is written by the call.
                let r = code(unsafe { dav1d_get_picture(ctx.cloned(), NonNull::new(&mut pic)) });
                if r == 0 {
                    let made = to_picture(&pic, flip);
                    // SAFETY: `pic` holds a picture from `dav1d_get_picture`.
                    unsafe { dav1d_picture_unref(NonNull::new(&mut pic)) };
                    out(made?);
                } else if r != eagain() {
                    // SAFETY: `data` is initialised.
                    unsafe { dav1d_data_unref(NonNull::new(&mut data)) };
                    return Err(describe(r));
                }
                if data.sz == 0 {
                    return Ok(());
                }
            }
        });
        if self.failed_inside() {
            return Err("the AV1 decoder failed on this file (it is damaged or not valid)".into());
        }
        r
    }

    /// Whether rav1d caught a panic of its own since this decoder began: its state is not trusted after that.
    pub fn failed_inside(&self) -> bool {
        rav1d_panics() > self.panics_at
    }

    /// The end of the stream: every picture still inside, in order.
    pub fn finish(&mut self, out: &mut dyn FnMut(Picture)) -> Res<()> {
        if self.failed_inside() {
            return Ok(());
        }
        let (ctx, flip) = (self.ctx.as_ref(), self.flip);
        guarded("the AV1 decoder", || loop {
            let mut pic = Dav1dPicture::default();
            // SAFETY: `ctx` is from `dav1d_open`; `pic` is written by the call.
            let r = code(unsafe { dav1d_get_picture(ctx.cloned(), NonNull::new(&mut pic)) });
            if r == 0 {
                let made = to_picture(&pic, flip);
                // SAFETY: `pic` holds a picture from `dav1d_get_picture`.
                unsafe { dav1d_picture_unref(NonNull::new(&mut pic)) };
                out(made?);
            } else if r == eagain() {
                return Ok(());
            } else {
                return Err(describe(r));
            }
        })
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let mut ctx = self.ctx.take();
        let _ = guarded("the AV1 decoder", || {
            // SAFETY: `ctx` is from `dav1d_open` and closed once.
            unsafe { dav1d_close(NonNull::new(&mut ctx)) };
            Ok(())
        });
    }
}

/// The picture as RGBA. The planes are read in place (no copy); rav1d allocates every plane row to its stride.
fn to_picture(pic: &Dav1dPicture, flip: bool) -> Res<Picture> {
    let (w, h) = (pic.p.w.max(0) as usize, pic.p.h.max(0) as usize);
    let layout = match pic.p.layout {
        x if x == rav1d::include::dav1d::headers::DAV1D_PIXEL_LAYOUT_I400 => Layout::I400,
        x if x == rav1d::include::dav1d::headers::DAV1D_PIXEL_LAYOUT_I420 => Layout::I420,
        x if x == rav1d::include::dav1d::headers::DAV1D_PIXEL_LAYOUT_I422 => Layout::I422,
        _ => Layout::I444,
    };
    let bpc = pic.p.bpc.max(8) as u32;
    if w == 0 || h == 0 || !(bpc == 8 || bpc == 10 || bpc == 12) {
        return Err(format!("a picture of {w}x{h} at {bpc} bits"));
    }
    let seq = pic.seq_hdr.ok_or("a picture without its sequence header")?;
    // SAFETY: the sequence header lives as long as the picture holds its reference.
    let (mc, range) = unsafe { (seq.as_ref().mtrx, seq.as_ref().color_range) };
    let matrix = yuv::matrix_from_cicp(mc as u8, h);
    let full = range != 0;
    let (_, ch) = layout.chroma_size(w, h);
    let mut rgba = Vec::new();
    let plane = |i: usize| pic.data[i].map(NonNull::as_ptr);
    let (ystride, cstride) = (pic.stride[0].unsigned_abs(), pic.stride[1].unsigned_abs());
    let y = plane(0).ok_or("a picture without luma")?;
    if bpc == 8 {
        // SAFETY: the plane has `h` rows of `stride` bytes; the chroma planes `ch` rows of `cstride`.
        let (ys, us, vs) = unsafe { (rows::<u8>(y, ystride, h), rows::<u8>(plane(1).unwrap_or(y), cstride, ch), rows::<u8>(plane(2).unwrap_or(y), cstride, ch)) };
        yuv::to_rgba(&Planes { w, h, layout, bpc, y: ys, y_stride: ystride, u: us, v: vs, c_stride: cstride }, matrix, full, flip, &mut rgba);
    } else {
        // SAFETY: 16-bit planes: `stride` bytes per row, aligned by the allocator.
        let (ys, us, vs) = unsafe { (rows::<u16>(y, ystride, h), rows::<u16>(plane(1).unwrap_or(y), cstride, ch), rows::<u16>(plane(2).unwrap_or(y), cstride, ch)) };
        yuv::to_rgba(&Planes { w, h, layout, bpc, y: ys, y_stride: ystride / 2, u: us, v: vs, c_stride: cstride / 2 }, matrix, full, flip, &mut rgba);
    }
    Ok(Picture { width: w, height: h, tag: pic.m.timestamp, matrix, full_range: full, bits: bpc, layout, rgba })
}

/// `rows` rows of a plane of `stride` bytes as samples.
///
/// # Safety
/// `p` must point at `stride * rows` readable bytes, aligned for `T`.
unsafe fn rows<'a, T>(p: *mut c_void, stride: usize, rows: usize) -> &'a [T] {
    // SAFETY: by the caller.
    unsafe { std::slice::from_raw_parts(p as *const T, stride * rows / std::mem::size_of::<T>()) }
}

#[cfg(test)]
pub(crate) mod tests;
