//! Math functions that give the same bits on every system (issue #700, umbrella #686).
//!
//! `f32::sin` and its relatives call the system's C library (glibc, the
//! Windows runtime, musl, macOS), and those differ in the last bit. A ghost or
//! a run file recorded on one system would then re-simulate differently on
//! another. These functions come from the pure-Rust `libm` crate, which is
//! compiled into the game and is the same code everywhere; Rust never fuses or
//! reorders floating-point operations, so the same inputs give the same bits
//! on every target (checked by the bit-pattern vectors in
//! `crates/ob-core/tests/detmath.rs`, run on Linux and on the Windows build).
//!
//! The simulation crates and the handling code call these instead of the
//! standard methods (#701), and write integer powers as explicit products (`powi`'s
//! helper differs between compilers and targets); glam's own trigonometry comes
//! from `libm` too (its `libm` feature). `scripts/checks/detmath.sh` fails on a
//! standard call or a `powi` there. `sqrt`, `abs`, `floor`, `ceil`, `round`,
//! `trunc`, `min`, `max` and `+ - * /` are exact by IEEE 754 and stay as they are.
//!
//! The `f32` functions are at the top level; the `f64` ones are in [`f64`].

macro_rules! unary {
    ($($(#[$m:meta])* $name:ident => $f:ident;)*) => {
        $($(#[$m])* #[inline] pub fn $name(x: f32) -> f32 { libm::$f(x) })*
    };
}

unary! {
    /// Sine, `x` in radians.
    sin => sinf;
    /// Cosine, `x` in radians.
    cos => cosf;
    /// Tangent, `x` in radians.
    tan => tanf;
    /// Arc sine, in `[-pi/2, pi/2]`.
    asin => asinf;
    /// Arc cosine, in `[0, pi]`.
    acos => acosf;
    /// Arc tangent, in `[-pi/2, pi/2]`.
    atan => atanf;
    /// `e` to the power `x`.
    exp => expf;
    /// `2` to the power `x`.
    exp2 => exp2f;
    /// Natural logarithm.
    ln => logf;
}

/// Sine and cosine of `x` (radians) in one call: `(sin, cos)`.
#[inline]
pub fn sin_cos(x: f32) -> (f32, f32) {
    libm::sincosf(x)
}

/// The angle of the point `(x, y)` from the x axis, `y.atan2(x)` order: `atan2(y, x)`.
#[inline]
pub fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}

/// `sqrt(x*x + y*y)` without an intermediate overflow.
#[inline]
pub fn hypot(x: f32, y: f32) -> f32 {
    libm::hypotf(x, y)
}

/// `x` to the power `y`.
#[inline]
pub fn powf(x: f32, y: f32) -> f32 {
    libm::powf(x, y)
}

/// `x * y + z` with a single rounding (fused multiply-add), in software on
/// every system, so a CPU without the instruction gives the same bits.
#[inline]
pub fn mul_add(x: f32, y: f32, z: f32) -> f32 {
    libm::fmaf(x, y, z)
}

/// The same functions on `f64`.
pub mod f64 {
    macro_rules! unary {
        ($($name:ident => $f:ident;)*) => {
            $(#[inline] pub fn $name(x: f64) -> f64 { libm::$f(x) })*
        };
    }
    unary! {
        sin => sin; cos => cos; tan => tan; asin => asin; acos => acos; atan => atan; exp => exp; exp2 => exp2; ln => log;
    }
    /// `(sin, cos)` of `x` (radians).
    #[inline]
    pub fn sin_cos(x: f64) -> (f64, f64) {
        libm::sincos(x)
    }
    /// `atan2(y, x)`.
    #[inline]
    pub fn atan2(y: f64, x: f64) -> f64 {
        libm::atan2(y, x)
    }
    /// `sqrt(x*x + y*y)`.
    #[inline]
    pub fn hypot(x: f64, y: f64) -> f64 {
        libm::hypot(x, y)
    }
    /// `x` to the power `y`.
    #[inline]
    pub fn powf(x: f64, y: f64) -> f64 {
        libm::pow(x, y)
    }
    /// Fused multiply-add, `x * y + z` with one rounding.
    #[inline]
    pub fn mul_add(x: f64, y: f64, z: f64) -> f64 {
        libm::fma(x, y, z)
    }
}
