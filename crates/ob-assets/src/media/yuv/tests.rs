use super::*;

const COLORS: [[u8; 3]; 9] = [[0, 0, 0], [255, 255, 255], [255, 0, 0], [0, 255, 0], [0, 0, 255], [128, 128, 128], [255, 128, 0], [0, 200, 200], [17, 99, 240]];

/// RGB to YCbCr by the standard's formulas, for a `bpc`-bit picture in limited or full range (the encoder's side).
fn forward(rgb: [u8; 3], kr: f64, kb: f64, bpc: u32, full: bool) -> [u16; 3] {
    let (r, g, b) = (f64::from(rgb[0]) / 255.0, f64::from(rgb[1]) / 255.0, f64::from(rgb[2]) / 255.0);
    let kg = 1.0 - kr - kb;
    let y = kr * r + kg * g + kb * b;
    let (cb, cr) = ((b - y) / (2.0 * (1.0 - kb)), (r - y) / (2.0 * (1.0 - kr)));
    let s = f64::from(1u32 << (bpc - 8));
    let q = |v: f64, off: f64, scale: f64| (v * scale * s + off * s).round() as u16;
    if full {
        let max = f64::from((1u32 << bpc) - 1);
        let c = |v: f64| (v * max + 128.0 * s).round().min(max) as u16;
        [(y * max).round() as u16, c(cb), c(cr)]
    } else {
        [q(y, 16.0, 219.0), q(cb, 128.0, 224.0), q(cr, 128.0, 224.0)]
    }
}

fn close(a: &[u8], want: [u8; 3], tol: i32, what: &str) {
    for i in 0..3 {
        assert!((i32::from(a[i]) - i32::from(want[i])).abs() <= tol, "{what}: got {:?}, want {want:?}", &a[..3]);
    }
    assert_eq!(a[3], 255);
}

fn run(layout: Layout, bpc: u32, matrix: Matrix, kr: f64, kb: f64, full: bool, tol: i32) {
    for c in COLORS {
        let [y, u, v] = forward(c, kr, kb, bpc, full);
        let (w, h) = (6, 4);
        let (cw, ch) = layout.chroma_size(w, h);
        let ys = vec![y; w * h];
        let us = vec![u; cw * ch];
        let vs = vec![v; cw * ch];
        let mut out = Vec::new();
        if bpc == 8 {
            let (y8, u8_, v8): (Vec<u8>, Vec<u8>, Vec<u8>) = (ys.iter().map(|&x| x as u8).collect(), us.iter().map(|&x| x as u8).collect(), vs.iter().map(|&x| x as u8).collect());
            to_rgba(&Planes { w, h, layout, bpc, y: &y8, y_stride: w, u: &u8_, v: &v8, c_stride: cw }, matrix, full, false, &mut out);
        } else {
            to_rgba(&Planes { w, h, layout, bpc, y: &ys, y_stride: w, u: &us, v: &vs, c_stride: cw }, matrix, full, false, &mut out);
        }
        for px in out.chunks(4) {
            close(px, c, tol, &format!("{layout:?} {bpc}-bit {matrix:?} full={full}"));
        }
    }
}

#[test]
fn bt709_bt601_and_bt2020_round_trip_in_both_ranges_and_all_depths() {
    for layout in [Layout::I420, Layout::I422, Layout::I444] {
        for full in [false, true] {
            run(layout, 8, Matrix::Bt709, 0.2126, 0.0722, full, 3);
            run(layout, 8, Matrix::Bt601, 0.299, 0.114, full, 3);
            run(layout, 8, Matrix::Bt2020, 0.2627, 0.0593, full, 3);
            run(layout, 10, Matrix::Bt709, 0.2126, 0.0722, full, 2);
            run(layout, 12, Matrix::Bt709, 0.2126, 0.0722, full, 2);
        }
    }
}

#[test]
fn the_matrix_matters_a_709_picture_read_as_601_is_off() {
    let [y, u, v] = forward([255, 0, 0], 0.2126, 0.0722, 8, false);
    let (w, h) = (2, 2);
    let mut a = Vec::new();
    let p = Planes { w, h, layout: Layout::I444, bpc: 8, y: &[y as u8; 4], y_stride: 2, u: &[u as u8; 4], v: &[v as u8; 4], c_stride: 2 };
    to_rgba(&p, Matrix::Bt709, false, false, &mut a);
    let mut b = Vec::new();
    to_rgba(&p, Matrix::Bt601, false, false, &mut b);
    assert!((i32::from(a[0]) - i32::from(b[0])).abs() > 10, "{a:?} {b:?}");
}

#[test]
fn the_range_matters_limited_black_and_white_reach_0_and_255() {
    let mut out = Vec::new();
    let p = Planes { w: 2, h: 1, layout: Layout::I444, bpc: 8, y: &[16u8, 235], y_stride: 2, u: &[128u8; 2], v: &[128u8; 2], c_stride: 2 };
    to_rgba(&p, Matrix::Bt709, false, false, &mut out);
    assert_eq!(&out[..4], &[0, 0, 0, 255]);
    assert_eq!(&out[4..8], &[255, 255, 255, 255]);
    // The same bytes read as full range stay inside it.
    to_rgba(&p, Matrix::Bt709, true, false, &mut out);
    assert_eq!(&out[..3], &[16, 16, 16]);
    assert_eq!(&out[4..7], &[235, 235, 235]);
}

#[test]
fn gray_pictures_and_identity_matrix_and_flip() {
    let mut out = Vec::new();
    let g = Planes::<u8> { w: 2, h: 2, layout: Layout::I400, bpc: 8, y: &[16, 235, 0, 255], y_stride: 2, u: &[], v: &[], c_stride: 0 };
    to_rgba(&g, Matrix::Bt709, false, false, &mut out);
    assert_eq!((&out[..3], &out[4..7]), (&[0u8, 0, 0][..], &[255u8, 255, 255][..]));
    // Flipped: the bottom row first.
    let mut flipped = Vec::new();
    to_rgba(&g, Matrix::Bt709, false, true, &mut flipped);
    assert_eq!(&flipped[..8], &out[8..16]);
    assert_eq!(&flipped[8..16], &out[..8]);
    // GBR: Y is green, U blue, V red (full range here).
    let i = Planes::<u8> { w: 1, h: 1, layout: Layout::I444, bpc: 8, y: &[10], y_stride: 1, u: &[20], v: &[30], c_stride: 1 };
    to_rgba(&i, matrix_from_cicp(0, 1080), true, false, &mut out);
    assert_eq!(&out[..4], &[30, 10, 20, 255]);
}

#[test]
fn unspecified_matrices_follow_the_height_and_odd_sizes_work() {
    assert_eq!(matrix_from_cicp(2, 1080), Matrix::Bt709);
    assert_eq!(matrix_from_cicp(2, 480), Matrix::Bt601);
    assert_eq!(matrix_from_cicp(1, 480), Matrix::Bt709);
    assert_eq!(matrix_from_cicp(6, 1080), Matrix::Bt601);
    assert_eq!(matrix_from_cicp(9, 1080), Matrix::Bt2020);
    // 5 × 3 in 4:2:0: chroma 3 × 2.
    let (w, h) = (5, 3);
    let (cw, ch) = Layout::I420.chroma_size(w, h);
    assert_eq!((cw, ch), (3, 2));
    let mut out = Vec::new();
    to_rgba(&Planes::<u8> { w, h, layout: Layout::I420, bpc: 8, y: &vec![100; w * h], y_stride: w, u: &vec![128; cw * ch], v: &vec![128; cw * ch], c_stride: cw }, Matrix::Bt709, false, false, &mut out);
    assert_eq!(out.len(), w * h * 4);
}
