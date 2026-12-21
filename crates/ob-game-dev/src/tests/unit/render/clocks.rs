//! `render::clocks`'s unit tests (were `crates/ob-game/src/render/clocks.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::render::clocks::*;

/// The ends bit for bit, monotonic, never past S_n; a clock that ran
/// back or has no S_{n−1} is S_n's.
#[test]
fn time_at_ends_are_exact_and_it_is_monotonic() {
    // The package clock's seconds over a few ticks (20, 19, 20 ms) and
    // a world clock far from 0 (f32 values, as captured).
    for (p, c) in [(0.02f32, 0.039f32), (1234.567, 1234.586), (1.0, 1.016_666_7), (0.0, 0.016_666_7)] {
        let (p, c) = (f64::from(p), f64::from(c));
        assert_eq!(time_at(Some(p), c, 0.0).to_bits(), p.to_bits());
        assert_eq!(time_at(Some(p), c, 1.0).to_bits(), c.to_bits());
        assert_eq!(time_at(Some(p), c, 1.5).to_bits(), c.to_bits());
        assert_eq!(time_at(Some(p), c, -0.1).to_bits(), p.to_bits());
        // The f32 the shaders get: the same ends.
        assert_eq!((time_at(Some(p), c, 0.0) as f32).to_bits(), (p as f32).to_bits());
        assert_eq!((time_at(Some(p), c, 1.0) as f32).to_bits(), (c as f32).to_bits());
        let mut last = p;
        for k in 0..=1000 {
            let t = time_at(Some(p), c, k as f32 / 1000.0);
            assert!(t >= last && t <= c, "{p}..{c} at {k}: {t} after {last}");
            last = t;
        }
        // Across the tick boundary: the next pair starts where this ended.
        let next = time_at(Some(c), c + 0.02, 0.0);
        assert!(next >= time_at(Some(p), c, 0.999_999));
    }
    assert_eq!(time_at(Some(5.0), 1.0, 0.5), 1.0, "a clock that ran back cuts");
    assert_eq!(time_at(None, 1.0, 0.5), 1.0, "no S_{{n−1}}: S_n");
}

/// The water's drawn clock `tick − lag` is exactly the blended clock.
#[test]
fn water_lag_gives_the_drawn_clock_exactly() {
    for (p, c) in [(1.0f32, 1.016_666_7f32), (1234.567, 1234.583_7), (99.99, 100.023)] {
        for k in 0..=64 {
            let w = time_at(Some(f64::from(p)), f64::from(c), k as f32 / 64.0) as f32;
            let clocks = DrawClocks::still(0.0, 0.0, Some(w));
            assert_eq!((c - clocks.water_lag(c)).to_bits(), w.to_bits(), "{p}..{c} at {k}");
        }
    }
    assert_eq!(DrawClocks::still(0.0, 0.0, None).water_lag(3.0), 0.0);
}
