//! Bit-pattern vectors for `ob_core::detmath` (issue #700): each function runs over two million inputs from a
//! fixed generator (a million raw bit patterns, so subnormals, infinities and NaNs too, and a million values in
//! the ranges the game uses), and the output bits are folded into one 64-bit digest per function. The digests
//! below were made on Linux x86-64; the same test must give them on every system (the Windows build under
//! Wine runs it too: scripts/checks/detmath_windows.sh). A NaN counts as one value, whatever its payload.
//!
//! To print the digests after a deliberate change (a `libm` upgrade): `DETMATH_PRINT=1 cargo test --release -p ob-core --test detmath -- --nocapture`.

use ob_core::detmath as dm;

const N: usize = 1_000_000;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn bits32(&mut self) -> f32 {
        f32::from_bits((self.next() >> 32) as u32)
    }
    /// Uniform in `[lo, hi)`.
    fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * ((self.next() >> 40) as f32 / (1u32 << 24) as f32)
    }
}

struct Digest(u64);
impl Digest {
    fn new() -> Self {
        Digest(0xcbf2_9ce4_8422_2325)
    }
    fn add32(&mut self, v: f32) {
        let b = if v.is_nan() { 0x7fc0_0000 } else { v.to_bits() };
        for k in 0..4 {
            self.0 = (self.0 ^ ((b >> (8 * k)) & 0xff) as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    fn add64(&mut self, v: f64) {
        let b = if v.is_nan() { 0x7ff8_0000_0000_0000 } else { v.to_bits() };
        for k in 0..8 {
            self.0 = (self.0 ^ ((b >> (8 * k)) & 0xff)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

/// The digest of `f` over the raw bit patterns and then over the game's ranges.
fn run1(seed: u64, ranges: &[(f32, f32)], f: impl Fn(f32) -> f32) -> u64 {
    let mut r = Rng(seed);
    let mut d = Digest::new();
    for _ in 0..N {
        let x = r.bits32();
        d.add32(f(x));
    }
    for i in 0..N {
        let (lo, hi) = ranges[i % ranges.len()];
        let x = r.range(lo, hi);
        d.add32(f(x));
    }
    d.0
}

fn run2(seed: u64, ranges: &[(f32, f32)], f: impl Fn(f32, f32) -> f32) -> u64 {
    let mut r = Rng(seed);
    let mut d = Digest::new();
    for _ in 0..N {
        let (x, y) = (r.bits32(), r.bits32());
        d.add32(f(x, y));
    }
    for i in 0..N {
        let (lo, hi) = ranges[i % ranges.len()];
        let (x, y) = (r.range(lo, hi), r.range(lo, hi));
        d.add32(f(x, y));
    }
    d.0
}

fn run3(seed: u64, f: impl Fn(f32, f32, f32) -> f32) -> u64 {
    let mut r = Rng(seed);
    let mut d = Digest::new();
    for _ in 0..N {
        d.add32(f(r.bits32(), r.bits32(), r.bits32()));
    }
    for _ in 0..N {
        d.add32(f(r.range(-1000.0, 1000.0), r.range(-1000.0, 1000.0), r.range(-1000.0, 1000.0)));
    }
    d.0
}

fn run64(seed: u64, f: impl Fn(f64) -> f64) -> u64 {
    let mut r = Rng(seed);
    let mut d = Digest::new();
    for _ in 0..N {
        d.add64(f(f64::from_bits(r.next())));
    }
    for _ in 0..N {
        d.add64(f(r.range(-100.0, 100.0) as f64 * 0.987_654_321));
    }
    d.0
}

const ANGLES: &[(f32, f32)] = &[(-7.0, 7.0), (-1000.0, 1000.0), (-0.01, 0.01)];
const UNIT: &[(f32, f32)] = &[(-1.0, 1.0), (-1.1, 1.1)];
const WIDE: &[(f32, f32)] = &[(-100.0, 100.0), (-1.0, 1.0), (-100000.0, 100000.0)];
const EXPS: &[(f32, f32)] = &[(-90.0, 90.0), (-5.0, 5.0)];
const POS: &[(f32, f32)] = &[(0.0, 10.0), (0.0, 1.0), (0.0, 100000.0)];

#[test]
fn vectors() {
    let want: &[(&str, u64)] = &[
        ("sin", 0x4c6541fbd80e98dd),
        ("cos", 0x2a122ddbbf691c42),
        ("sin_cos", 0xd91fafe8f8c0c88a),
        ("tan", 0xa47d82768531f06a),
        ("asin", 0xce250131d238092b),
        ("acos", 0xa2be95cce4215e53),
        ("atan", 0x3cafcfd12e1345a6),
        ("atan2", 0x62b99b64e5d3edd9),
        ("hypot", 0x506f1a877ef60fe0),
        ("exp", 0x819346c1c43130c0),
        ("exp2", 0x3aac017cbae594f7),
        ("ln", 0xcaca85779ad958a8),
        ("powf", 0x1f92c4fabe8249f8),
        ("mul_add", 0xc3297182a4ca260d),
        ("f64_sin_cos", 0xf27a514de00467a8),
        ("f64_atan2_powf", 0xc828f0507d365698),
    ];
    let got: Vec<(&str, u64)> = vec![
        ("sin", run1(1, ANGLES, dm::sin)),
        ("cos", run1(2, ANGLES, dm::cos)),
        (
            "sin_cos",
            run1(3, ANGLES, |x| {
                let (s, c) = dm::sin_cos(x);
                s * 3.0 + c
            }),
        ),
        ("tan", run1(4, ANGLES, dm::tan)),
        ("asin", run1(5, UNIT, dm::asin)),
        ("acos", run1(6, UNIT, dm::acos)),
        ("atan", run1(7, WIDE, dm::atan)),
        ("atan2", run2(8, WIDE, dm::atan2)),
        ("hypot", run2(9, WIDE, dm::hypot)),
        ("exp", run1(10, EXPS, dm::exp)),
        ("exp2", run1(16, EXPS, dm::exp2)),
        ("ln", run1(11, POS, dm::ln)),
        ("powf", run2(12, POS, dm::powf)),
        ("mul_add", run3(13, dm::mul_add)),
        (
            "f64_sin_cos",
            run64(14, |x| {
                let (s, c) = dm::f64::sin_cos(x);
                s * 3.0 + c
            }),
        ),
        (
            "f64_atan2_powf",
            run64(15, |x| {
                dm::f64::atan2(x, 1.5)
                    + dm::f64::powf(x.abs(), 0.37)
                    + dm::f64::mul_add(x, 2.0, 1.0)
                    + dm::f64::exp2(x * 0.01)
            }),
        ),
    ];
    if std::env::var_os("DETMATH_PRINT").is_some() {
        for (n, v) in &got {
            println!("        (\"{n}\", {v:#018x}),");
        }
    }
    for ((n, g), (wn, w)) in got.iter().zip(want) {
        assert_eq!(n, wn);
        assert_eq!(g, w, "detmath::{n} digest {g:#018x}, want {w:#018x}");
    }
}

/// Spot values that must be exact or close, so a digest cannot pin a broken function.
#[test]
fn sanity() {
    assert_eq!(dm::sin(0.0), 0.0);
    assert_eq!(dm::cos(0.0), 1.0);
    assert!((dm::sin(std::f32::consts::FRAC_PI_2) - 1.0).abs() < 1e-6);
    assert!((dm::atan2(1.0, 1.0) - std::f32::consts::FRAC_PI_4).abs() < 1e-6);
    assert_eq!(dm::hypot(3.0, 4.0), 5.0);
    assert_eq!(dm::powf(2.0, 10.0), 1024.0);
    assert_eq!(dm::exp(0.0), 1.0);
    assert_eq!(dm::exp2(10.0), 1024.0);
    assert_eq!(dm::ln(1.0), 0.0);
    assert_eq!(dm::mul_add(2.0, 3.0, 1.0), 7.0);
    // The fused multiply-add rounds once: this product-then-add loses the low bit.
    let (a, b, c) = (1.0 + f32::EPSILON, 1.0 - f32::EPSILON, -1.0);
    assert_eq!(dm::mul_add(a, b, c), -f32::EPSILON * f32::EPSILON);
    assert_eq!(a * b + c, 0.0);
    assert_eq!(dm::f64::hypot(3.0, 4.0), 5.0);
}

/// The cost of one call, detmath against the standard method (the system's C library), in ns on this machine:
/// `cargo test --release -p ob-core --test detmath cost -- --ignored --nocapture` (docs/notes/performance/budget.md "Same-everywhere math").
#[test]
#[ignore]
fn cost() {
    use std::hint::black_box;
    use std::time::Instant;
    const M: usize = 4_000_000;
    let mut r = Rng(99);
    let xs: Vec<f32> = (0..4096).map(|_| r.range(-7.0, 7.0)).collect();
    let ps: Vec<f32> = (0..4096).map(|_| r.range(0.01, 10.0)).collect();
    fn t(name: &str, f: impl Fn(f32, f32) -> f32, g: impl Fn(f32, f32) -> f32, xs: &[f32], ps: &[f32]) {
        let run = |h: &dyn Fn(f32, f32) -> f32| {
            let mut best = f64::MAX;
            for _ in 0..5 {
                let t0 = Instant::now();
                let mut acc = 0.0f32;
                for i in 0..M {
                    acc += h(black_box(xs[i & 4095]), black_box(ps[(i * 7) & 4095]));
                }
                black_box(acc);
                best = best.min(t0.elapsed().as_secs_f64() * 1e9 / M as f64);
            }
            best
        };
        let (a, b) = (run(&f), run(&g));
        println!("{name:10} std {a:6.2} ns   detmath {b:6.2} ns   (+{:.2} ns)", b - a);
    }
    t("sin", |x, _| x.sin(), |x, _| dm::sin(x), &xs, &ps);
    t("cos", |x, _| x.cos(), |x, _| dm::cos(x), &xs, &ps);
    t(
        "sin_cos",
        |x, _| {
            let (s, c) = x.sin_cos();
            s + c
        },
        |x, _| {
            let (s, c) = dm::sin_cos(x);
            s + c
        },
        &xs,
        &ps,
    );
    t("tan", |x, _| x.tan(), |x, _| dm::tan(x), &xs, &ps);
    t("asin", |x, _| (x * 0.14).asin(), |x, _| dm::asin(x * 0.14), &xs, &ps);
    t("acos", |x, _| (x * 0.14).acos(), |x, _| dm::acos(x * 0.14), &xs, &ps);
    t("atan", |x, _| x.atan(), |x, _| dm::atan(x), &xs, &ps);
    t("atan2", |x, y| x.atan2(y), |x, y| dm::atan2(x, y), &xs, &ps);
    t("hypot", |x, y| x.hypot(y), |x, y| dm::hypot(x, y), &xs, &ps);
    t("exp", |x, _| x.exp(), |x, _| dm::exp(x), &xs, &ps);
    t("exp2", |x, _| x.exp2(), |x, _| dm::exp2(x), &xs, &ps);
    t("ln", |_, y| y.ln(), |_, y| dm::ln(y), &xs, &ps);
    t("powf", |_, y| y.powf(1.37), |_, y| dm::powf(y, 1.37), &xs, &ps);
    t("mul_add", |x, y| x.mul_add(y, 0.5), |x, y| dm::mul_add(x, y, 0.5), &xs, &ps);
}
