//! Planar YUV (8, 10 or 12 bits; 4:0:0, 4:2:0, 4:2:2, 4:4:4) to 8-bit RGBA with the picture's own range and matrix.
//!
//! The matrix is the stream's (CICP matrix coefficients, `matrix_from_cicp`): BT.709 for HD, BT.601 for SD and for
//! "unspecified" below 720 lines, BT.2020 non-constant luminance, and the identity matrix (GBR). The range is the
//! stream's (limited 16–235 / 16–240 scaled to the bit depth, or full). Chroma is replicated to the luma pixels it
//! covers. Nothing is tone-mapped: an HDR stream is shown as SDR with its matrix. Fixed point with 16 fractional bits,
//! integer only, so the result is the same on every machine.

/// How the planes are sampled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    I400,
    I420,
    I422,
    I444,
}

impl Layout {
    /// The width and height of a chroma plane for a `w` × `h` picture.
    pub fn chroma_size(self, w: usize, h: usize) -> (usize, usize) {
        match self {
            Layout::I400 => (0, 0),
            Layout::I420 => (w.div_ceil(2), h.div_ceil(2)),
            Layout::I422 => (w.div_ceil(2), h),
            Layout::I444 => (w, h),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    Bt709,
    Bt601,
    Bt2020,
    /// GBR / RGB carried as YUV: G in Y, B in U, R in V.
    Identity,
}

impl Matrix {
    /// (Kr, Kb) in 1/10000.
    fn k(self) -> (i64, i64) {
        match self {
            Matrix::Bt709 => (2126, 722),
            Matrix::Bt601 | Matrix::Identity => (2990, 1140),
            Matrix::Bt2020 => (2627, 593),
        }
    }
}

/// The matrix of CICP matrix coefficients `mc` for a picture `height` lines high (2 is "unspecified": HD is BT.709, the
/// rest BT.601, as players take it).
pub fn matrix_from_cicp(mc: u8, height: usize) -> Matrix {
    match mc {
        0 => Matrix::Identity,
        1 => Matrix::Bt709,
        5 | 6 => Matrix::Bt601,
        9 | 10 => Matrix::Bt2020,
        _ if height >= 720 => Matrix::Bt709,
        _ => Matrix::Bt601,
    }
}

/// A sample of a plane.
pub trait Sample: Copy {
    fn get(self) -> i32;
}
impl Sample for u8 {
    #[inline(always)]
    fn get(self) -> i32 {
        i32::from(self)
    }
}
impl Sample for u16 {
    #[inline(always)]
    fn get(self) -> i32 {
        i32::from(self)
    }
}

/// The planes of a picture; strides are in samples.
pub struct Planes<'a, T> {
    pub w: usize,
    pub h: usize,
    pub layout: Layout,
    pub bpc: u32,
    pub y: &'a [T],
    pub y_stride: usize,
    pub u: &'a [T],
    pub v: &'a [T],
    pub c_stride: usize,
}

#[derive(Clone, Copy, Debug)]
struct Coef {
    y_off: i32,
    y_mul: i32,
    c_off: i32,
    rv: i32,
    gu: i32,
    gv: i32,
    bu: i32,
    identity: bool,
}

const Q: u32 = 16;

fn coefficients(matrix: Matrix, full: bool, bpc: u32) -> Coef {
    let shift = bpc - 8;
    let one = 1i64 << Q;
    // The scale from the stream's range to 0..255 (luma) and to −127.5..127.5 (chroma), in Q16.
    let (y_off, y_scale, c_scale) = if full {
        let max = (1i64 << bpc) - 1;
        (0, 255 * one / max, 255 * one / max)
    } else {
        (16 << shift, 255 * one / (219 << shift), 255 * one / (224 << shift))
    };
    let (kr, kb) = matrix.k();
    let kg = 10000 - kr - kb;
    // Chroma gains: R = Y + 2(1−Kr)·Cr, B = Y + 2(1−Kb)·Cb, G from the luma equation.
    let rv = 2 * (10000 - kr) * c_scale / 10000;
    let bu = 2 * (10000 - kb) * c_scale / 10000;
    let gu = -(2 * (10000 - kb) * kb * c_scale / (10000 * kg));
    let gv = -(2 * (10000 - kr) * kr * c_scale / (10000 * kg));
    Coef { y_off: y_off as i32, y_mul: y_scale as i32, c_off: 128 << shift, rv: rv as i32, gu: gu as i32, gv: gv as i32, bu: bu as i32, identity: matrix == Matrix::Identity }
}

#[inline(always)]
fn clamp8(v: i32) -> u8 {
    (v >> Q).clamp(0, 255) as u8
}

/// Writes the RGBA of `p` to `out` (`w * h * 4` bytes). With `flip` the rows go bottom-up (the order the movie texture of
/// the original's VP6 frames has).
pub fn to_rgba<T: Sample>(p: &Planes<T>, matrix: Matrix, full_range: bool, flip: bool, out: &mut Vec<u8>) {
    let (w, h) = (p.w, p.h);
    out.clear();
    out.resize(w * h * 4, 255);
    if w == 0 || h == 0 {
        return;
    }
    let c = coefficients(matrix, full_range, p.bpc);
    let round = 1i32 << (Q - 1);
    let (cw, _) = p.layout.chroma_size(w, h);
    let (sx, sy) = match p.layout {
        Layout::I420 => (1, 1),
        Layout::I422 => (1, 0),
        _ => (0, 0),
    };
    for y in 0..h {
        let ys = &p.y[y * p.y_stride..y * p.y_stride + w];
        let orow = if flip { h - 1 - y } else { y };
        let dst = &mut out[orow * w * 4..(orow + 1) * w * 4];
        if p.layout == Layout::I400 {
            for (x, px) in dst.chunks_exact_mut(4).enumerate() {
                let l = clamp8((ys[x].get() - c.y_off) * c.y_mul + round);
                px[..3].fill(l);
            }
            continue;
        }
        let cy = (y >> sy) * p.c_stride;
        let us = &p.u[cy..cy + cw];
        let vs = &p.v[cy..cy + cw];
        for (x, px) in dst.chunks_exact_mut(4).enumerate() {
            let (ur, vr) = (us[x >> sx].get(), vs[x >> sx].get());
            let yy = (ys[x].get() - c.y_off) * c.y_mul + round;
            if c.identity {
                // GBR: Y is green, U blue, V red, each scaled as luma is.
                px[0] = clamp8((vr - c.y_off) * c.y_mul + round);
                px[1] = clamp8(yy);
                px[2] = clamp8((ur - c.y_off) * c.y_mul + round);
            } else {
                let (u, v) = (ur - c.c_off, vr - c.c_off);
                px[0] = clamp8(yy + c.rv * v);
                px[1] = clamp8(yy + c.gu * u + c.gv * v);
                px[2] = clamp8(yy + c.bu * u);
            }
        }
    }
}

#[cfg(test)]
mod tests;
